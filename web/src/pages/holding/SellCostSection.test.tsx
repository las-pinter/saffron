import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { I18nextProvider } from 'react-i18next'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import { formatMoney, type Account, type AccountHoldings } from '@/lib/book'
import { ACCOUNT, STATE } from '@/test/bookFixtures'
import { fakeApi } from '@/test/fakeApi'
import { SELL_COST } from '@/test/reportFixtures'
import { SellCostSection } from './SellCostSection'

const PATH = '/portfolios/7/instruments/3/sell-cost'

interface Overrides {
  accounts?: Account[]
  lots?: AccountHoldings[]
  latest?: { close: string; currency: string } | null
}

function renderSection(overrides: Overrides = {}) {
  render(
    <I18nextProvider i18n={i18n}>
      <SellCostSection
        portfolioId={7}
        instrumentId={3}
        accounts={[ACCOUNT]}
        lots={[STATE]}
        latest={{ close: '60', currency: 'EUR' }}
        {...overrides}
      />
    </I18nextProvider>,
  )
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('SellCostSection', () => {
  it('prices the whole holding at the latest close', async () => {
    const calls = fakeApi({ [`GET ${PATH}`]: { body: SELL_COST } })
    renderSection()

    expect(await screen.findByText(formatMoney('600', 'EUR'))).toBeInTheDocument()
    expect(screen.getByText(formatMoney('300', 'EUR'))).toBeInTheDocument()
    expect(screen.getByText(formatMoney('120', 'EUR'))).toBeInTheDocument()
    expect(screen.getByText(formatMoney('299', 'EUR'))).toBeInTheDocument()
    expect(screen.getByText(formatMoney('1000', 'EUR'))).toBeInTheDocument()
    expect(screen.getByText('Deduction').parentElement).toHaveTextContent('Actual cost')
    expect(
      screen.getByText('The 1,000 euro small-disposal tests leave this sale out of the year.'),
    ).toBeInTheDocument()
    expect(
      screen.getByText(`6 units bought 10/01/2025 at ${formatMoney('50', 'EUR')}`),
    ).toBeInTheDocument()

    const sent = calls.find((call) => call.method === 'GET' && call.path === PATH)
    const query = new URLSearchParams(sent?.query)
    expect(query.get('account_id')).toBe('11')
    expect(query.get('quantity')).toBe('10')
    expect(query.get('price')).toBe('60')
  })

  it('names a deduction rule it has no label for by its own value', async () => {
    fakeApi({ [`GET ${PATH}`]: { body: { ...SELL_COST, rule: 'pooled' } } })
    renderSection()

    await screen.findByText(formatMoney('600', 'EUR'))
    expect(screen.getByText('Deduction').nextElementSibling?.textContent).toBe('pooled')
  })

  it('re-prices when the fee changes', async () => {
    const calls = fakeApi({ [`GET ${PATH}`]: { body: SELL_COST } })
    renderSection()

    await screen.findByText(formatMoney('600', 'EUR'))
    await userEvent.type(screen.getByLabelText('Fee (EUR)'), '2')
    await waitFor(() => {
      const last = calls.filter((call) => call.path === PATH).at(-1)
      expect(new URLSearchParams(last?.query).get('fee')).toBe('2')
    })
  })

  it('re-prices when the units change', async () => {
    const calls = fakeApi({
      [`GET ${PATH}`]: (call) => {
        const quantity = new URLSearchParams(call.query).get('quantity')
        return {
          body:
            quantity === '5'
              ? { ...SELL_COST, quantity: '5', gross: '500', actual_cost: '250', gain: '249' }
              : SELL_COST,
        }
      },
    })
    renderSection()

    await screen.findByText(formatMoney('600', 'EUR'))
    const units = screen.getByLabelText('Units to sell')
    await userEvent.clear(units)
    await userEvent.type(units, '5')

    expect(await screen.findByText(formatMoney('500', 'EUR'))).toBeInTheDocument()
    const last = calls.filter((call) => call.path === PATH).at(-1)
    expect(new URLSearchParams(last?.query).get('quantity')).toBe('5')

    // A further digit keeps the draft valid, so only the changed units can move it.
    await userEvent.type(units, '0')
    expect(await screen.findByText(formatMoney('600', 'EUR'))).toBeInTheDocument()
    const updated = calls.filter((call) => call.path === PATH).at(-1)
    expect(new URLSearchParams(updated?.query).get('quantity')).toBe('50')
  })

  it('re-prices when the price changes', async () => {
    const calls = fakeApi({
      [`GET ${PATH}`]: (call) => {
        const price = new URLSearchParams(call.query).get('price')
        return {
          body:
            price === '70'
              ? { ...SELL_COST, price: '70', gross: '700', actual_cost: '300', gain: '399' }
              : SELL_COST,
        }
      },
    })
    renderSection()

    await screen.findByText(formatMoney('600', 'EUR'))
    const priceField = screen.getByLabelText('Price per unit (EUR)')
    await userEvent.clear(priceField)
    await userEvent.type(priceField, '70')

    expect(await screen.findByText(formatMoney('700', 'EUR'))).toBeInTheDocument()
    const last = calls.filter((call) => call.path === PATH).at(-1)
    expect(new URLSearchParams(last?.query).get('price')).toBe('70')
  })

  it('reads a negative tax as tax the sale saves', async () => {
    fakeApi({ [`GET ${PATH}`]: { body: { ...SELL_COST, tax: '-120', deemed_cost: '110' } } })
    renderSection()

    expect(await screen.findByText('Tax it lowers the year by')).toBeInTheDocument()
    expect(screen.getByText(formatMoney('120', 'EUR'))).toBeInTheDocument()
  })

  it('shows the estimate refusal', async () => {
    fakeApi({
      [`GET ${PATH}`]: {
        status: 409,
        body: {
          error: 'outside_estimate',
          message: 'an equity savings account is taxed only on withdrawal',
        },
      },
    })
    renderSection()

    expect(
      await screen.findByText('an equity savings account is taxed only on withdrawal'),
    ).toBeInTheDocument()
  })

  it('leaves the price out when the latest close is in another currency', () => {
    fakeApi({ [`GET ${PATH}`]: { body: SELL_COST } })
    renderSection({ latest: { close: '60', currency: 'USD' } })

    expect(screen.getByLabelText('Price per unit (EUR)')).toHaveValue('')
    expect(screen.getByText('Enter the units and a price to see the cost.')).toBeInTheDocument()
  })

  it('prices the account chosen from the picker', async () => {
    const broker = { ...ACCOUNT, id: 12, name: 'Broker', currency: 'USD' }
    const brokerState: AccountHoldings = {
      ...STATE,
      account_id: 12,
      currency: 'USD',
      holdings: [
        { instrument_id: 3, quantity: '4', cost_basis: '200', average_cost: '50', lots: [] },
      ],
    }
    const calls = fakeApi({ [`GET ${PATH}`]: { body: SELL_COST } })
    renderSection({ accounts: [ACCOUNT, broker], lots: [STATE, brokerState] })

    expect(await screen.findByText(formatMoney('600', 'EUR'))).toBeInTheDocument()
    await userEvent.selectOptions(screen.getByLabelText('Account'), '12')

    // The broker's price is entered in its own currency.
    expect(screen.getByLabelText('Price per unit (USD)')).toHaveValue('')
    await userEvent.type(screen.getByLabelText('Price per unit (USD)'), '100')
    await screen.findByText(formatMoney('600', 'EUR'))

    const last = calls.filter((call) => call.path === PATH).at(-1)
    const query = new URLSearchParams(last?.query)
    expect(query.get('account_id')).toBe('12')
    expect(query.get('quantity')).toBe('4')
    expect(query.get('price')).toBe('100')
  })
})
