import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { formatMoney, formatQuantity, type Instrument } from '@/lib/book'
import type { Formula } from '@/lib/formulas'
import { formatDate, formatShare, todayIso } from '@/lib/format'
import { rangeQuery } from '@/lib/performance'
import { ACCOUNT, BUY, DIVIDEND, NOKIA, PORTFOLIO, STATE, amount } from '@/test/bookFixtures'
import { fakeApi } from '@/test/fakeApi'
import { renderApp } from '@/test/renderApp'
import { ODDS, OUTLOOK, POSITIONS, PRICES, REASON, SELL_COST, report } from '@/test/reportFixtures'

beforeEach(() => {
  window.localStorage.clear()
})

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('HoldingPage', () => {
  it('shows the price, the lots, and the position figures', async () => {
    fakeApi(report())
    renderApp('/holdings/3')

    expect(await screen.findByRole('heading', { name: 'Nokia' })).toBeInTheDocument()
    expect(screen.getByText(formatMoney('60', 'EUR'))).toBeInTheDocument()

    const lots = within(await screen.findByRole('region', { name: 'Purchase lots' }))
    expect(await lots.findByText(formatDate('2026-11-20'))).toBeInTheDocument()
    expect(lots.getByText(formatQuantity('10'))).toBeInTheDocument()
    expect(lots.getByText(formatMoney('50', 'EUR'))).toBeInTheDocument()

    const row = POSITIONS.positions[0]!
    const stats = within(await screen.findByRole('region', { name: 'Your position' }))
    expect(stats.getByText(formatMoney(row.value, POSITIONS.base_currency))).toBeInTheDocument()
    expect(stats.getByText(formatShare(row.weight_percent))).toBeInTheDocument()
    expect(stats.getByText(/▲ .*100\.00/)).toBeInTheDocument()
  })

  it('refreshes the sell-cost card after a sale is recorded', async () => {
    let sold = false
    const after = {
      ...STATE,
      holdings: [
        {
          ...STATE.holdings[0]!,
          quantity: '6',
          lots: [{ ...STATE.holdings[0]!.lots[0]!, quantity: '6' }],
        },
      ],
    }
    fakeApi({
      ...report(),
      'POST /portfolios/7/transactions': () => {
        sold = true
        return { body: { ...BUY, id: 31, kind: 'sell', quantity: '4', price: '60' } }
      },
      'GET /portfolios/7/holdings': () => ({ body: [sold ? after : STATE] }),
    })
    renderApp('/holdings/3')

    const card = within(await screen.findByRole('region', { name: 'What would selling cost?' }))
    await waitFor(() => expect(card.getByLabelText('Units to sell')).toHaveValue('10'))

    const transactions = within(await screen.findByRole('region', { name: 'Transactions' }))
    await userEvent.click(transactions.getByRole('button', { name: 'Add transaction' }))
    const form = within(await screen.findByRole('form', { name: 'Add transaction' }))
    await userEvent.selectOptions(form.getByLabelText('Kind'), 'sell')
    await userEvent.type(form.getByLabelText('Units'), '4')
    await userEvent.type(form.getByLabelText('Price'), '60')
    await userEvent.click(form.getByRole('button', { name: 'Save' }))

    await waitFor(() => {
      const refreshed = within(screen.getByRole('region', { name: 'What would selling cost?' }))
      expect(refreshed.getByLabelText('Units to sell')).toHaveValue('6')
    })
  })

  it('prefills the sell-cost card from the instrument the page moved to', async () => {
    const other: Instrument = {
      ...NOKIA,
      id: 4,
      name: 'Other Co',
      latest_price: { ...NOKIA.latest_price!, close: '25' },
    }
    const state = {
      ...STATE,
      holdings: [
        ...STATE.holdings,
        {
          ...STATE.holdings[0]!,
          instrument_id: 4,
          quantity: '20',
          cost_basis: '400',
          average_cost: '20',
          lots: [{ acquired: '2026-10-01', quantity: '20', unit_cost: '20' }],
        },
      ],
    }
    fakeApi({
      ...report(),
      'GET /portfolios/7/holdings': { body: [state] },
      'GET /instruments/4': { body: other },
      'GET /instruments/4/prices': { body: PRICES },
      'GET /portfolios/7/instruments/4/odds': { body: ODDS },
      'GET /portfolios/7/instruments/4/outlook': { body: { ...OUTLOOK, instrument_id: 4 } },
      'GET /portfolios/7/instruments/4/reason': { body: { ...REASON, instrument_id: 4 } },
      'GET /portfolios/7/instruments/4/sell-cost': { body: SELL_COST },
    })
    const router = renderApp('/holdings/3')

    const card = within(await screen.findByRole('region', { name: 'What would selling cost?' }))
    await waitFor(() => expect(card.getByLabelText('Units to sell')).toHaveValue('10'))

    await act(async () => {
      await router.navigate('/holdings/4')
    })

    await waitFor(() => {
      const next = within(screen.getByRole('region', { name: 'What would selling cost?' }))
      expect(next.getByLabelText('Units to sell')).toHaveValue('20')
      expect(next.getByLabelText('Price per unit (EUR)')).toHaveValue('25')
    })
  })

  it('shows the data odds and the index filling a short horizon', async () => {
    fakeApi(report())
    renderApp('/holdings/3')

    const odds = within(await screen.findByRole('region', { name: 'Data odds' }))
    const fiveYears = within(await odds.findByRole('region', { name: '5 years' }))
    expect(fiveYears.getByText('Ended positive')).toBeInTheDocument()
    expect(fiveYears.getByText('Periods')).toBeInTheDocument()
    expect(fiveYears.getByText(/Based on \^STOXX50E, not this instrument\./)).toBeInTheDocument()
    expect(odds.getByText(/Past periods, not a forecast\./)).toBeInTheDocument()
    expect(odds.getByText('Benchmark: iShares Core MSCI World')).toBeInTheDocument()
  })

  it('saves a stand-in from the holding page', async () => {
    let instrument: Instrument = { ...NOKIA }
    const calls = fakeApi({
      ...report(),
      'PUT /instruments/3/stand-in': (call) => {
        const body = call.body as { symbol: string | null }
        instrument = {
          ...instrument,
          stand_in:
            body.symbol === null
              ? { symbol: '^STOXX50E', chosen: false }
              : { symbol: body.symbol, chosen: true },
        }
        return { body: instrument }
      },
    })
    renderApp('/holdings/3')

    const odds = within(await screen.findByRole('region', { name: 'Data odds' }))
    const input = odds.getByLabelText('Stand-in index')
    expect(input).toHaveValue('^STOXX50E')
    await userEvent.clear(input)
    await userEvent.type(input, 'EEM')
    await userEvent.click(odds.getByRole('button', { name: 'Set stand-in' }))

    await waitFor(() => {
      const saved = calls.find(
        (call) => call.method === 'PUT' && call.path === '/instruments/3/stand-in',
      )
      expect(saved?.body).toEqual({ symbol: 'EEM' })
    })
  })

  it('returns the stand-in to the default from the holding page', async () => {
    let instrument: Instrument = { ...NOKIA, stand_in: { symbol: 'EEM', chosen: true } }
    const calls = fakeApi({
      ...report(),
      'PUT /instruments/3/stand-in': (call) => {
        const body = call.body as { symbol: string | null }
        instrument = {
          ...instrument,
          stand_in:
            body.symbol === null
              ? { symbol: '^STOXX50E', chosen: false }
              : { symbol: body.symbol, chosen: true },
        }
        return { body: instrument }
      },
    })
    renderApp('/holdings/3')

    const odds = within(await screen.findByRole('region', { name: 'Data odds' }))
    await userEvent.click(odds.getByRole('button', { name: 'Use default' }))

    await waitFor(() => {
      const saved = calls.find(
        (call) => call.method === 'PUT' && call.path === '/instruments/3/stand-in',
      )
      expect(saved?.body).toEqual({ symbol: null })
    })
    expect(await odds.findByText('Current: ^STOXX50E (default)')).toBeInTheDocument()
  })

  it('shows the outlook with its scenarios, risks, and scored chances', async () => {
    fakeApi(report())
    renderApp('/holdings/3')

    const outlook = within(await screen.findByRole('region', { name: 'Outlook' }))
    expect(await outlook.findByText('Speculation, not a forecast.')).toBeInTheDocument()
    expect(outlook.getByText('Orders keep growing and the margin holds.')).toBeInTheDocument()
    expect(outlook.getByText('The price stays in its recent range.')).toBeInTheDocument()
    expect(outlook.getByText('Demand falls and margins compress.')).toBeInTheDocument()
    expect(outlook.getByText('Rates stay high')).toBeInTheDocument()
    expect(outlook.getByText('62%')).toBeInTheDocument()
    expect(
      outlook.getByText(/Model Brier: 0\.010 above zero, 0\.360 beats, 0\.640 falls\./),
    ).toBeInTheDocument()
    expect(
      outlook.getByText(/Data odds Brier: 0\.160 above zero, 0\.250 beats, 0\.490 falls\./),
    ).toBeInTheDocument()
    expect(
      outlook.getAllByText(
        'Unscored: this horizon has not passed, or no close near its end was found.',
      ),
    ).toHaveLength(2)
    expect(outlook.getByText(/not a buy or sell call/)).toBeInTheDocument()
    expect(outlook.getByText(/^Asked .* · gpt-4\.1/)).toBeInTheDocument()
  })

  it('puts the outlook card after the data odds', async () => {
    fakeApi(report())
    renderApp('/holdings/3')

    const odds = await screen.findByRole('region', { name: 'Data odds' })
    const outlook = await screen.findByRole('region', { name: 'Outlook' })
    expect(odds.compareDocumentPosition(outlook) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  })

  it('hides the ask button from a viewer', async () => {
    fakeApi({ ...report(), 'GET /portfolios': { body: [{ ...PORTFOLIO, role: 'viewer' }] } })
    renderApp('/holdings/3')

    const outlook = within(await screen.findByRole('region', { name: 'Outlook' }))
    expect(await outlook.findByText('Speculation, not a forecast.')).toBeInTheDocument()
    expect(outlook.queryByRole('button', { name: 'Ask again' })).toBeNull()
  })

  it('asks for a fresh outlook from the holding page', async () => {
    const fresh = { ...OUTLOOK, bull: 'A new bull case from the model.' }
    fakeApi({
      ...report(),
      'POST /portfolios/7/instruments/3/outlook': { body: fresh },
    })
    renderApp('/holdings/3')

    const outlook = within(await screen.findByRole('region', { name: 'Outlook' }))
    await userEvent.click(await outlook.findByRole('button', { name: 'Ask again' }))

    expect(await outlook.findByText('A new bull case from the model.')).toBeInTheDocument()
  })

  it('shows a failed outlook read as an error, not as no outlook', async () => {
    fakeApi({
      ...report(),
      'GET /portfolios/7/instruments/3/outlook': {
        status: 500,
        body: { error: 'internal', message: 'the outlook could not be read' },
      },
    })
    renderApp('/holdings/3')

    const outlook = within(await screen.findByRole('region', { name: 'Outlook' }))
    expect(await outlook.findByText('the outlook could not be read')).toBeInTheDocument()
    expect(outlook.queryByText('No outlook yet for this instrument.')).toBeNull()
    expect(outlook.queryByRole('button', { name: 'Ask for an outlook' })).toBeNull()
  })

  it('says when a passed horizon has no data odds to score', async () => {
    const scored = OUTLOOK.horizons[0]!
    fakeApi({
      ...report(),
      'GET /portfolios/7/instruments/3/outlook': {
        body: {
          ...OUTLOOK,
          horizons: [
            {
              ...scored,
              score: { ...scored.score!, data: null },
            },
            ...OUTLOOK.horizons.slice(1),
          ],
        },
      },
    })
    renderApp('/holdings/3')

    const outlook = within(await screen.findByRole('region', { name: 'Outlook' }))
    expect(await outlook.findByText('No data odds to score for this horizon.')).toBeInTheDocument()
  })

  it('offers an owner the ask button when none is stored', async () => {
    const fresh = { ...OUTLOOK, bull: 'A first bull case from the model.' }
    fakeApi({
      ...report(),
      'GET /portfolios/7/instruments/3/outlook': { status: 404, body: { error: 'not_found' } },
      'POST /portfolios/7/instruments/3/outlook': { body: fresh },
    })
    renderApp('/holdings/3')

    const outlook = within(await screen.findByRole('region', { name: 'Outlook' }))
    await userEvent.click(await outlook.findByRole('button', { name: 'Ask for an outlook' }))

    expect(await outlook.findByText('A first bull case from the model.')).toBeInTheDocument()
  })

  it('uses up the day after one ask and says so', async () => {
    fakeApi({
      ...report(),
      'GET /portfolios/7/instruments/3/outlook': {
        body: { ...OUTLOOK, asked_on: todayIso() },
      },
    })
    renderApp('/holdings/3')

    const outlook = within(await screen.findByRole('region', { name: 'Outlook' }))
    const again = await outlook.findByRole('button', { name: 'Ask again' })
    expect(again).toBeDisabled()
    expect(
      outlook.getByText('One outlook per instrument and day. Ask again tomorrow.'),
    ).toBeInTheDocument()
  })

  it('draws the price with the buys marked', async () => {
    fakeApi(report())
    renderApp('/holdings/3')

    const price = within(await screen.findByRole('region', { name: 'Price' }))
    expect(
      await price.findByRole('group', { name: /Nokia price from .* 1 buy marker$/ }),
    ).toBeVisible()
    expect(price.getByText(`Your average cost ${formatMoney('50', 'EUR')}`)).toBeInTheDocument()
    expect(price.getByText('Buys')).toBeInTheDocument()
  })

  it('enters a price for an instrument no provider prices', async () => {
    const date = todayIso()
    const price = {
      date,
      close: '6.50',
      currency: 'EUR',
      source: 'manual',
      as_of: `${date}T00:00:00Z`,
      checked_at: `${date}T12:00:00Z`,
      stale: false,
    }
    let instrument: Instrument = { ...NOKIA, latest_price: null }
    const calls = fakeApi({
      ...report(),
      'GET /instruments/3': () => ({ body: instrument }),
      'GET /instruments/3/prices': { body: [] },
      [`PUT /instruments/3/prices/${date}`]: () => {
        instrument = { ...instrument, latest_price: price }
        return { body: price }
      },
    })
    renderApp('/holdings/3')

    const priceRegion = within(await screen.findByRole('region', { name: 'Price' }))
    expect(priceRegion.getByLabelText('Date')).toHaveValue(formatDate(date))
    await userEvent.type(priceRegion.getByLabelText('Price (EUR)'), '6.50')
    await userEvent.click(priceRegion.getByRole('button', { name: 'Add price' }))

    expect(await screen.findByText(formatMoney('6.50', 'EUR'))).toBeInTheDocument()
    expect(amount(calls, `/instruments/3/prices/${date}`, 'PUT')[0]?.body).toEqual({
      close: '6.50',
    })
    // The save changes the figures, so the formula values read again.
    await waitFor(() => {
      const reads = calls.filter(
        (call) => call.method === 'GET' && call.path === '/portfolios/7/formulas',
      )
      expect(reads.length).toBeGreaterThan(1)
    })
  })

  it('offers no price form when a provider prices the instrument', async () => {
    fakeApi(report())
    renderApp('/holdings/3')

    const priceRegion = within(await screen.findByRole('region', { name: 'Price' }))
    expect(priceRegion.queryByLabelText('Price (EUR)')).toBeNull()
  })

  it("shows the server's refusal of a manual price", async () => {
    const date = todayIso()
    fakeApi({
      ...report(),
      'GET /instruments/3': { body: { ...NOKIA, latest_price: null } },
      'GET /instruments/3/prices': { body: [] },
      [`PUT /instruments/3/prices/${date}`]: {
        status: 400,
        body: {
          error: 'future_date',
          message: 'a price cannot be entered for a day that has not come',
        },
      },
    })
    renderApp('/holdings/3')

    const priceRegion = within(await screen.findByRole('region', { name: 'Price' }))
    await userEvent.type(priceRegion.getByLabelText('Price (EUR)'), '6.50')
    await userEvent.click(priceRegion.getByRole('button', { name: 'Add price' }))

    expect(
      await screen.findByText('a price cannot be entered for a day that has not come'),
    ).toBeInTheDocument()
  })

  it('lists only the instrument transactions', async () => {
    fakeApi(report())
    renderApp('/holdings/3')

    const transactions = within(await screen.findByRole('region', { name: 'Transactions' }))
    expect(await transactions.findByText('Buy')).toBeInTheDocument()
    expect(transactions.getByText('Dividend')).toBeInTheDocument()
    // The fee names no instrument, so it does not belong here.
    expect(transactions.queryByText('Fee')).toBeNull()
  })

  it('adds a transaction for this instrument from its page', async () => {
    let rows = [BUY, DIVIDEND]
    const calls = fakeApi({
      ...report(),
      // A second open account, listed first, must not win over the one holding it.
      'GET /portfolios/7/accounts': {
        body: [{ ...ACCOUNT, id: 12, name: 'Broker' }, ACCOUNT],
      },
      'GET /portfolios/7/transactions': () => ({ body: rows }),
      'POST /portfolios/7/transactions': () => {
        const created = { ...BUY, id: 23, date: '2026-11-30' }
        rows = [...rows, created]
        return { body: created }
      },
    })
    renderApp('/holdings/3')

    const transactions = within(await screen.findByRole('region', { name: 'Transactions' }))
    await userEvent.click(await transactions.findByRole('button', { name: 'Add transaction' }))
    const form = within(await screen.findByRole('form', { name: 'Add transaction' }))
    expect(form.getByRole('button', { name: 'Change' })).toBeInTheDocument()
    expect(form.getByLabelText('Account')).toHaveValue('11')

    await userEvent.type(form.getByLabelText('Units'), '2')
    await userEvent.type(form.getByLabelText('Price'), '60')
    await userEvent.click(form.getByRole('button', { name: 'Save' }))

    expect(await screen.findByText('Transaction recorded.')).toBeInTheDocument()
    expect(amount(calls, '/portfolios/7/transactions', 'POST')[0]?.body).toMatchObject({
      instrument_id: 3,
      account_id: 11,
      quantity: '2',
      price: '60',
    })
    expect(await transactions.findByText(formatDate('2026-11-30'))).toBeInTheDocument()
  })

  it('hides the add action from a viewer', async () => {
    fakeApi({ ...report(), 'GET /portfolios': { body: [{ ...PORTFOLIO, role: 'viewer' }] } })
    renderApp('/holdings/3')

    const transactions = within(await screen.findByRole('region', { name: 'Transactions' }))
    expect(await transactions.findByText('Buy')).toBeInTheDocument()
    expect(transactions.queryByRole('button', { name: 'Add transaction' })).toBeNull()
  })

  it('quotes the unrealised gain in the account currency, not the price currency', async () => {
    const row = POSITIONS.positions[0]!
    fakeApi({
      ...report(),
      'GET /portfolios/7/positions': {
        body: {
          ...POSITIONS,
          positions: [
            {
              ...row,
              instrument_currency: 'USD',
              account_currency: 'USD',
              unrealised: '35',
            },
          ],
        },
      },
    })
    renderApp('/holdings/3')

    const stats = within(await screen.findByRole('region', { name: 'Your position' }))
    expect(await stats.findByText(/▲ .*35\.00/)).toBeInTheDocument()
    expect(stats.queryByText(formatMoney('35', 'EUR'))).toBeNull()
  })

  it('shows the lots and says the price is unknown when the holding is unpriced', async () => {
    fakeApi({
      ...report(),
      'GET /portfolios/7/positions': {
        body: { ...POSITIONS, positions: [], unpriced_instruments: [3] },
      },
    })
    renderApp('/holdings/3')

    const lots = within(await screen.findByRole('region', { name: 'Purchase lots' }))
    expect(await lots.findByText(formatMoney('50', 'EUR'))).toBeInTheDocument()
    const stats = within(await screen.findByRole('region', { name: 'Your position' }))
    expect(stats.getByText('Held, but no price is known yet.')).toBeInTheDocument()
  })

  it('draws the average-cost line in the price currency, the lots in the account currency', async () => {
    const row = POSITIONS.positions[0]!
    fakeApi({
      ...report(),
      'GET /portfolios/7/positions': {
        body: {
          ...POSITIONS,
          positions: [{ ...row, average_cost: '50', average_cost_instrument: '45' }],
        },
      },
    })
    renderApp('/holdings/3')

    const price = within(await screen.findByRole('region', { name: 'Price' }))
    expect(
      await price.findByText(`Your average cost ${formatMoney('45', 'EUR')}`),
    ).toBeInTheDocument()
    const lots = within(await screen.findByRole('region', { name: 'Purchase lots' }))
    expect(
      lots.getByText(`Average cost ${formatMoney('50', 'EUR')} · 10 units`),
    ).toBeInTheDocument()
  })

  it('says the rate is unknown when no exchange rate is known', async () => {
    fakeApi({
      ...report(),
      'GET /portfolios/7/positions': {
        body: { ...POSITIONS, positions: [], unpriced_currencies: ['EUR'] },
      },
    })
    renderApp('/holdings/3')

    const stats = within(await screen.findByRole('region', { name: 'Your position' }))
    expect(stats.getByText('Held, but no exchange rate is known yet.')).toBeInTheDocument()
  })

  it('does not blame a rate gap in another currency', async () => {
    fakeApi({
      ...report(),
      'GET /portfolios/7/positions': {
        body: { ...POSITIONS, positions: [], unpriced_currencies: ['USD'] },
      },
    })
    renderApp('/holdings/3')

    const stats = within(await screen.findByRole('region', { name: 'Your position' }))
    expect(stats.getByText('Held, but no price is known yet.')).toBeInTheDocument()
  })

  it('warns when an account holding the instrument could not be valued', async () => {
    const second = { ...STATE, account_id: 12 }
    fakeApi({
      ...report(),
      'GET /portfolios/7/holdings': { body: [STATE, second] },
    })
    renderApp('/holdings/3')

    const stats = within(await screen.findByRole('region', { name: 'Your position' }))
    expect(
      stats.getByText("One account's holding is left out of the valuation."),
    ).toBeInTheDocument()
  })

  it('counts one buy marker per day', async () => {
    const secondBuy = { ...BUY, id: 23 }
    fakeApi({
      ...report(),
      'GET /portfolios/7/transactions': { body: [BUY, secondBuy, DIVIDEND] },
    })
    renderApp('/holdings/3')

    const price = within(await screen.findByRole('region', { name: 'Price' }))
    expect(await price.findByRole('group', { name: /1 buy marker$/ })).toBeInTheDocument()
  })

  it('asks for the whole history when All is chosen', async () => {
    const calls = fakeApi(report())
    renderApp('/holdings/3')

    await userEvent.click(await screen.findByRole('button', { name: 'All' }))

    const asked = calls.filter((call) => call.path === '/instruments/3/prices').at(-1)
    expect(asked?.query).toBe('?from=0001-01-01')
  })

  it('starts on the default range when another portfolio is chosen', async () => {
    const cottage = { ...PORTFOLIO, id: 8, name: 'Cottage' }
    const calls = fakeApi({
      ...report(),
      'GET /portfolios': { body: [PORTFOLIO, cottage] },
      'GET /portfolios/8/holdings': { body: [STATE] },
      'GET /portfolios/8/transactions': { body: [BUY] },
      'GET /portfolios/8/positions': { body: POSITIONS },
      'GET /portfolios/8/accounts': { body: [ACCOUNT] },
    })
    renderApp('/holdings/3')

    await screen.findByRole('heading', { name: 'Nokia' })
    await userEvent.click(screen.getByRole('button', { name: '3M' }))
    await userEvent.click(await screen.findByRole('button', { name: /Cottage/ }))

    await waitFor(() => {
      const asked = calls.filter((call) => call.path === '/instruments/3/prices').at(-1)
      expect(asked?.query).toBe(rangeQuery('1Y'))
    })
  })

  it('shows the holding formulas with their values', async () => {
    const formula: Formula = {
      id: 9,
      name: 'Held units',
      scope: 'holding',
      expression: 'holding.quantity',
      description: 'The units this account holds.',
      format: 'number',
      show_as_metric: true,
      alert: null,
      values: [{ account_id: 11, kind: 'number', text: '10', unavailable: null }],
      created_at: '2026-12-01T10:00:00Z',
      updated_at: '2026-12-01T10:00:00Z',
    }
    const calls = fakeApi({
      ...report(),
      'GET /portfolios/7/formulas': { body: [formula] },
    })
    renderApp('/holdings/3')

    const panel = within(await screen.findByRole('region', { name: 'Custom metrics' }))
    expect(await panel.findByText('Held units')).toBeInTheDocument()
    const decimals = new Intl.NumberFormat(undefined, {
      minimumFractionDigits: 2,
      maximumFractionDigits: 2,
    })
    expect(panel.getByText(decimals.format(10))).toBeInTheDocument()
    const read = calls.find(
      (call) => call.method === 'GET' && call.path === '/portfolios/7/formulas',
    )
    expect(read?.query).toBe('?instrument_id=3')
  })

  it('shows the failure when the portfolio list cannot be read', async () => {
    fakeApi({
      ...report(),
      'GET /portfolios': {
        status: 500,
        body: { error: 'internal', message: 'the portfolios are unavailable' },
      },
    })
    renderApp('/holdings/3')

    expect(await screen.findByRole('alert')).toHaveTextContent('the portfolios are unavailable')
  })

  it('shows the failure when the instrument cannot be read', async () => {
    fakeApi({
      ...report(),
      'GET /instruments/3': {
        status: 500,
        body: { error: 'internal', message: 'the instrument is unavailable' },
      },
    })
    renderApp('/holdings/3')

    expect(await screen.findByText('the instrument is unavailable')).toBeInTheDocument()
    expect(screen.queryByRole('region', { name: 'Purchase lots' })).toBeNull()
  })
})
