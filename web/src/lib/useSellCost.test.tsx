import { act, renderHook, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { I18nextProvider } from 'react-i18next'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import { fakeApi, type Reply } from '@/test/fakeApi'
import { SELL_COST } from '@/test/reportFixtures'
import { useSellCost, type SaleInputs } from './useSellCost'

const PATH = 'GET /portfolios/7/instruments/3/sell-cost'

const SALE: SaleInputs = {
  portfolioId: 7,
  instrumentId: 3,
  accountId: 11,
  quantity: '10',
  price: '60',
  fee: '',
}

function wrapper({ children }: { children: ReactNode }) {
  return <I18nextProvider i18n={i18n}>{children}</I18nextProvider>
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('useSellCost', () => {
  it('never shows an older answer under a newer draft', async () => {
    const pending: Array<(reply: Reply) => void> = []
    fakeApi({
      [PATH]: () =>
        new Promise<Reply>((resolve) => {
          pending.push(resolve)
        }),
    })
    const { result, rerender } = renderHook((props: SaleInputs) => useSellCost(props), {
      initialProps: SALE,
      wrapper,
    })

    await waitFor(() => expect(pending).toHaveLength(1))
    rerender({ ...SALE, quantity: '4' })
    await waitFor(() => expect(pending).toHaveLength(2))

    await act(async () => {
      pending[1]?.({ body: { ...SELL_COST, quantity: '4', gross: '400' } })
    })
    expect(result.current.cost?.gross).toBe('400')

    await act(async () => {
      pending[0]?.({ body: SELL_COST })
    })
    expect(result.current.cost?.gross).toBe('400')
  })

  it('asks nothing for amounts the engine would not read as decimals', async () => {
    const calls = fakeApi({ [PATH]: { body: SELL_COST } })
    const { result, rerender } = renderHook((props: SaleInputs) => useSellCost(props), {
      initialProps: { ...SALE, quantity: '1e3' },
      wrapper,
    })

    expect(result.current.ready).toBe(false)
    rerender({ ...SALE, quantity: '0' })
    expect(result.current.ready).toBe(false)
    rerender({ ...SALE, price: '0x10' })
    expect(result.current.ready).toBe(false)
    rerender({ ...SALE, fee: '1,5' })
    expect(result.current.ready).toBe(false)
    rerender({ ...SALE, quantity: '2', blocked: true })
    expect(result.current.ready).toBe(false)
    await new Promise((resolve) => setTimeout(resolve, 500))
    expect(
      calls.filter((call) => call.path === '/portfolios/7/instruments/3/sell-cost'),
    ).toHaveLength(0)

    rerender({ ...SALE, quantity: '0.5', price: '60' })
    expect(result.current.ready).toBe(true)
    await waitFor(() =>
      expect(
        calls.filter((call) => call.path === '/portfolios/7/instruments/3/sell-cost'),
      ).toHaveLength(1),
    )
    await waitFor(() => expect(result.current.cost?.gross).toBe('600'))

    // Withholding the figures after a result has arrived hides it too.
    rerender({ ...SALE, quantity: '0.5', price: '60', blocked: true })
    expect(result.current.ready).toBe(false)
    expect(result.current.cost).toBeNull()
  })

  it('drops a shown answer when a later request for the same amounts fails', async () => {
    let requests = 0
    fakeApi({
      [PATH]: () => {
        requests += 1
        return requests === 1
          ? { body: SELL_COST }
          : {
              status: 409,
              body: { error: 'not_enough_units', message: 'the account holds fewer units' },
            }
      },
    })
    const { result, rerender } = renderHook((props: SaleInputs) => useSellCost(props), {
      initialProps: { ...SALE, quantity: '6' },
      wrapper,
    })

    await waitFor(() => expect(result.current.cost?.gross).toBe('600'))
    // Trailing space keeps the trimmed amounts, so the key is the same.
    rerender({ ...SALE, quantity: '6 ' })
    await waitFor(() => expect(result.current.error).toBe('the account holds fewer units'))
    expect(result.current.cost).toBeNull()
  })
})
