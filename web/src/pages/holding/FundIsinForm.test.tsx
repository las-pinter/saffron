import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Instrument } from '@/lib/book'
import { NOKIA } from '@/test/bookFixtures'
import { fakeApi } from '@/test/fakeApi'
import { renderApp } from '@/test/renderApp'
import { report } from '@/test/reportFixtures'

const FUND: Instrument = { ...NOKIA, kind: 'fund', name: 'World Index A', isin: null }
const MATCH = { isin: 'FI4000261128', name: 'OP-Maailma Indeksi A', provider: 'ft' }

beforeEach(() => {
  window.localStorage.clear()
})

afterEach(() => {
  vi.unstubAllGlobals()
})

async function checkIsin() {
  await userEvent.type(await screen.findByLabelText('ISIN'), 'FI4000261128')
  await userEvent.click(screen.getByRole('button', { name: 'Check ISIN' }))
}

describe('FundIsinForm', () => {
  it('saves the ISIN once the named fund is confirmed', async () => {
    let instrument = FUND
    const calls = fakeApi({
      ...report(),
      'GET /instruments/3': () => ({ body: instrument }),
      'GET /instruments/3/isin': { body: MATCH },
      'PUT /instruments/3/isin': () => {
        instrument = { ...FUND, isin: MATCH.isin }
        return { body: instrument }
      },
    })
    renderApp('/holdings/3')

    await checkIsin()
    expect(await screen.findByText(/FI4000261128 is OP-Maailma Indeksi A\./)).toBeInTheDocument()
    expect(calls.some((call) => call.method === 'PUT')).toBe(false)
    await userEvent.click(screen.getByRole('button', { name: 'Yes, save it' }))

    await waitFor(() => expect(screen.queryByText(/This fund has no ISIN/)).toBeNull())
    const saved = calls.find((call) => call.method === 'PUT')
    expect(saved?.body).toEqual({ isin: 'FI4000261128' })
    expect(screen.getByText(/FI4000261128 · /)).toBeInTheDocument()
  })

  it('goes back to the field when the named fund is another one', async () => {
    const calls = fakeApi({
      ...report(),
      'GET /instruments/3': { body: FUND },
      'GET /instruments/3/isin': { body: MATCH },
    })
    renderApp('/holdings/3')

    await checkIsin()
    await userEvent.click(await screen.findByRole('button', { name: 'Enter another' }))

    expect(screen.getByLabelText('ISIN')).toHaveValue('FI4000261128')
    expect(calls.some((call) => call.method === 'PUT')).toBe(false)
  })

  it('shows why an ISIN was refused', async () => {
    fakeApi({
      ...report(),
      'GET /instruments/3': { body: FUND },
      'GET /instruments/3/isin': {
        status: 400,
        body: { error: 'unknown_isin', message: 'no fund source lists this ISIN' },
      },
    })
    renderApp('/holdings/3')

    await checkIsin()

    expect(await screen.findByText('no fund source lists this ISIN')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Yes, save it' })).toBeNull()
  })

  it.each([
    ['a fund with an ISIN', { ...FUND, isin: 'FI4000261128' }],
    ['a stock without one', { ...FUND, kind: 'stock' }],
  ])('is not offered for %s', async (_, instrument) => {
    fakeApi({ ...report(), 'GET /instruments/3': { body: instrument } })
    renderApp('/holdings/3')

    await screen.findByRole('heading', { name: 'World Index A' })

    expect(screen.queryByText(/This fund has no ISIN/)).toBeNull()
  })
})
