import { fireEvent, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { formatMoney } from '@/lib/book'
import { formatDate, todayIso } from '@/lib/format'
import {
  ACCOUNT,
  BUY,
  DIVIDEND,
  HIT,
  NOKIA,
  amount,
  book,
  dividendDate,
  editDate,
} from '@/test/bookFixtures'
import { fakeApi } from '@/test/fakeApi'
import { SELL_COST } from '@/test/reportFixtures'
import { renderApp } from '@/test/renderApp'

beforeEach(() => {
  window.localStorage.clear()
})

afterEach(() => {
  vi.unstubAllGlobals()
})

/** The page's transaction list, once the book has arrived. */
async function list() {
  return within(await screen.findByRole('region', { name: 'Transactions' }))
}

describe('TransactionsSection', () => {
  it('records a buy with an instrument found by search', async () => {
    const calls = fakeApi({
      ...book(),
      'GET /instruments/lookup': { body: { isin: null, results: [HIT] } },
      'POST /portfolios/7/transactions': { body: { ...BUY, id: 22 } },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(transactions.getByRole('button', { name: 'Add transaction' }))
    await userEvent.type(await screen.findByLabelText('Find an instrument'), 'Nokia')
    await userEvent.click(screen.getByRole('button', { name: 'Search' }))
    await userEvent.click(await screen.findByRole('button', { name: /Nokia Oyj/ }))
    expect(await screen.findByRole('button', { name: 'Change' })).toBeInTheDocument()

    await userEvent.type(screen.getByLabelText('Units'), '10')
    await userEvent.type(screen.getByLabelText('Price'), '4.50')
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))

    expect(await screen.findByText('Transaction recorded.')).toBeInTheDocument()
    const sent = amount(calls, '/portfolios/7/transactions', 'POST')[0]?.body
    expect(sent).toEqual({
      account_id: 11,
      kind: 'buy',
      date: expect.stringMatching(/^\d{4}-\d{2}-\d{2}$/),
      instrument_id: 3,
      quantity: '10',
      price: '4.50',
    })
    expect(amount(calls, '/instruments/lookup')[0]?.path).toBe('/instruments/lookup')
  })

  it('shows what the sale being entered would cost', async () => {
    const calls = fakeApi({
      ...book(),
      'GET /portfolios/7/instruments/3/sell-cost': { body: SELL_COST },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(transactions.getByRole('button', { name: 'Add transaction' }))
    const form = within(await screen.findByRole('form', { name: 'Add transaction' }))
    await userEvent.selectOptions(form.getByLabelText('Kind'), 'sell')
    const picks = within(form.getByRole('group', { name: 'Recent and held' }))
    await userEvent.click(picks.getByRole('button', { name: /Nokia/ }))
    await userEvent.type(form.getByLabelText('Units'), '6')
    await userEvent.type(form.getByLabelText('Price'), '100')

    expect(await form.findByText(formatMoney('600', 'EUR'))).toBeInTheDocument()
    expect(form.getByText(`Priced for today, ${formatDate(SELL_COST.day)}.`)).toBeInTheDocument()
    const sent = amount(calls, '/portfolios/7/instruments/3/sell-cost')[0]
    const query = new URLSearchParams(sent?.query)
    expect(query.get('account_id')).toBe('11')
    expect(query.get('quantity')).toBe('6')
    expect(query.get('price')).toBe('100')
  })

  it('withholds the sale figures for a row in another currency', async () => {
    const calls = fakeApi({
      ...book(),
      'GET /portfolios/7/instruments/3/sell-cost': { body: SELL_COST },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(transactions.getByRole('button', { name: 'Add transaction' }))
    const form = within(await screen.findByRole('form', { name: 'Add transaction' }))
    await userEvent.selectOptions(form.getByLabelText('Kind'), 'sell')
    const picks = within(form.getByRole('group', { name: 'Recent and held' }))
    await userEvent.click(picks.getByRole('button', { name: /Nokia/ }))
    await userEvent.type(form.getByLabelText('Currency'), 'USD')
    await userEvent.type(form.getByLabelText('Units'), '6')
    await userEvent.type(form.getByLabelText('Price'), '100')

    expect(
      form.getByText(
        "The estimate prices a sale in the account's currency; this row is in another currency.",
      ),
    ).toBeInTheDocument()
    // Give the 400 ms debounce its chance: no request may leave for this row.
    await new Promise((resolve) => setTimeout(resolve, 500))
    expect(amount(calls, '/portfolios/7/instruments/3/sell-cost')).toHaveLength(0)
  })

  it('says the sale preview prices today, not the form day', async () => {
    fakeApi({
      ...book(),
      'GET /portfolios/7/instruments/3/sell-cost': { body: SELL_COST },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(transactions.getByRole('button', { name: 'Add transaction' }))
    const form = within(await screen.findByRole('form', { name: 'Add transaction' }))
    await userEvent.selectOptions(form.getByLabelText('Kind'), 'sell')
    const picks = within(form.getByRole('group', { name: 'Recent and held' }))
    await userEvent.click(picks.getByRole('button', { name: /Nokia/ }))
    const date = form.getByLabelText('Date')
    await userEvent.clear(date)
    await userEvent.type(date, '20/11/2026')
    await userEvent.type(form.getByLabelText('Units'), '6')
    await userEvent.type(form.getByLabelText('Price'), '100')

    expect(
      await form.findByText(`Priced for today, ${formatDate(SELL_COST.day)}, not for 20/11/2026.`),
    ).toBeInTheDocument()
  })

  it('compares the form day with the day the engine priced', async () => {
    const priced = '2026-11-25'
    fakeApi({
      ...book(),
      'GET /portfolios/7/instruments/3/sell-cost': { body: { ...SELL_COST, day: priced } },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(transactions.getByRole('button', { name: 'Add transaction' }))
    const form = within(await screen.findByRole('form', { name: 'Add transaction' }))
    await userEvent.selectOptions(form.getByLabelText('Kind'), 'sell')
    const picks = within(form.getByRole('group', { name: 'Recent and held' }))
    await userEvent.click(picks.getByRole('button', { name: /Nokia/ }))
    await userEvent.type(form.getByLabelText('Units'), '6')
    await userEvent.type(form.getByLabelText('Price'), '100')

    expect(
      await form.findByText(`Priced for today, 25/11/2026, not for ${formatDate(todayIso())}.`),
    ).toBeInTheDocument()
  })

  it('prices today while the form day is unfinished', async () => {
    fakeApi({
      ...book(),
      'GET /portfolios/7/instruments/3/sell-cost': { body: SELL_COST },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(transactions.getByRole('button', { name: 'Add transaction' }))
    const form = within(await screen.findByRole('form', { name: 'Add transaction' }))
    await userEvent.selectOptions(form.getByLabelText('Kind'), 'sell')
    const picks = within(form.getByRole('group', { name: 'Recent and held' }))
    await userEvent.click(picks.getByRole('button', { name: /Nokia/ }))
    await userEvent.type(form.getByLabelText('Units'), '6')
    await userEvent.type(form.getByLabelText('Price'), '100')
    expect(
      await form.findByText(`Priced for today, ${formatDate(SELL_COST.day)}.`),
    ).toBeInTheDocument()

    await userEvent.clear(form.getByLabelText('Date'))
    expect(form.getByText(`Priced for today, ${formatDate(SELL_COST.day)}.`)).toBeInTheDocument()
  })

  it('forwards a sale fee to the preview', async () => {
    const calls = fakeApi({
      ...book(),
      'GET /portfolios/7/instruments/3/sell-cost': { body: SELL_COST },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(transactions.getByRole('button', { name: 'Add transaction' }))
    const form = within(await screen.findByRole('form', { name: 'Add transaction' }))
    await userEvent.selectOptions(form.getByLabelText('Kind'), 'sell')
    const picks = within(form.getByRole('group', { name: 'Recent and held' }))
    await userEvent.click(picks.getByRole('button', { name: /Nokia/ }))
    await userEvent.type(form.getByLabelText('Units'), '6')
    await userEvent.type(form.getByLabelText('Price'), '100')
    await userEvent.type(form.getByLabelText('Fee'), '5')

    expect(await form.findByText(formatMoney('600', 'EUR'))).toBeInTheDocument()
    const sent = amount(calls, '/portfolios/7/instruments/3/sell-cost').at(-1)
    expect(new URLSearchParams(sent?.query).get('fee')).toBe('5')
  })

  it('shows no sale preview while editing a stored sell', async () => {
    const sell = {
      ...BUY,
      id: 25,
      kind: 'sell' as const,
      date: '2026-11-22',
      quantity: '4',
      price: '60',
    }
    const calls = fakeApi({
      ...book(),
      'GET /portfolios/7/transactions': { body: [BUY, sell] },
      'GET /portfolios/7/instruments/3/sell-cost': { body: SELL_COST },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(
      await transactions.findByRole('button', {
        name: `Edit sell of Nokia on ${formatDate('2026-11-22')}`,
      }),
    )
    const form = within(await screen.findByRole('form', { name: 'Edit transaction' }))
    expect(form.getByLabelText('Units')).toHaveValue('4')
    expect(form.queryByRole('region', { name: 'What this sale would cost' })).toBeNull()
    await new Promise((resolve) => setTimeout(resolve, 500))
    expect(amount(calls, '/portfolios/7/instruments/3/sell-cost')).toHaveLength(0)
  })

  it('adds an OP fund with its provider', async () => {
    const fund = { ...NOKIA, id: 9, kind: 'fund', name: 'OP-Metsänomistaja', isin: 'FI4000108436' }
    const calls = fakeApi({
      ...book(),
      'GET /instruments/lookup': {
        body: {
          isin: 'FI4000108436',
          results: [
            {
              provider: 'op',
              symbol: 'FI4000108436',
              name: 'OP-Metsänomistaja',
              kind: 'fund',
              exchange: null,
              instrument_id: null,
            },
          ],
        },
      },
      'POST /instruments': { body: fund },
      'POST /portfolios/7/transactions': { body: { ...BUY, id: 24 } },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(transactions.getByRole('button', { name: 'Add transaction' }))
    await userEvent.type(await screen.findByLabelText('Find an instrument'), 'metsänomistaja')
    await userEvent.click(screen.getByRole('button', { name: 'Search' }))
    await userEvent.click(await screen.findByRole('button', { name: /OP-Metsänomistaja/ }))

    expect(await screen.findByRole('button', { name: 'Change' })).toBeInTheDocument()
    expect(amount(calls, '/instruments', 'POST')[0]?.body).toEqual({
      symbol: 'FI4000108436',
      provider: 'op',
      isin: 'FI4000108436',
    })
  })

  it('adds an instrument by hand without a provider', async () => {
    const fund = { ...NOKIA, id: 12, kind: 'fund', name: 'Private Fund', isin: null }
    const calls = fakeApi({
      ...book(),
      'POST /instruments': { body: fund },
      'POST /portfolios/7/transactions': { body: { ...BUY, id: 25 } },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(transactions.getByRole('button', { name: 'Add transaction' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Add an instrument by hand' }))
    const manual = within(await screen.findByRole('group', { name: 'Add an instrument by hand' }))
    await userEvent.type(manual.getByLabelText('Name'), 'Private Fund')
    await userEvent.clear(manual.getByLabelText('Currency'))
    await userEvent.type(manual.getByLabelText('Currency'), 'usd')
    await userEvent.click(manual.getByRole('button', { name: 'Add instrument' }))

    expect(await screen.findByRole('button', { name: 'Change' })).toBeInTheDocument()
    expect(amount(calls, '/instruments', 'POST')[0]?.body).toEqual({
      provider: 'manual',
      name: 'Private Fund',
      kind: 'fund',
      currency: 'USD',
    })
  })

  it('fills the instrument from a quick pick without a search', async () => {
    const calls = fakeApi({
      ...book(),
      'POST /portfolios/7/transactions': { body: { ...BUY, id: 22 } },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(transactions.getByRole('button', { name: 'Add transaction' }))
    const form = within(await screen.findByRole('form', { name: 'Add transaction' }))
    const picks = within(form.getByRole('group', { name: 'Recent and held' }))
    await userEvent.click(picks.getByRole('button', { name: /Nokia/ }))
    expect(await screen.findByRole('button', { name: 'Change' })).toBeInTheDocument()

    await userEvent.type(form.getByLabelText('Units'), '10')
    await userEvent.type(form.getByLabelText('Price'), '4.50')
    await userEvent.click(form.getByRole('button', { name: 'Save' }))

    expect(await screen.findByText('Transaction recorded.')).toBeInTheDocument()
    expect(amount(calls, '/portfolios/7/transactions', 'POST')[0]?.body).toMatchObject({
      instrument_id: 3,
      quantity: '10',
      price: '4.50',
    })
    expect(amount(calls, '/instruments/lookup')).toHaveLength(0)
  })

  it('clears the previous search when a quick pick is chosen', async () => {
    fakeApi({
      ...book(),
      'GET /instruments/lookup': { body: { isin: null, results: [HIT] } },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(transactions.getByRole('button', { name: 'Add transaction' }))
    const form = within(await screen.findByRole('form', { name: 'Add transaction' }))
    await userEvent.type(form.getByLabelText('Find an instrument'), 'Nokia')
    await userEvent.click(form.getByRole('button', { name: 'Search' }))
    expect(await form.findByRole('button', { name: /Nokia Oyj/ })).toBeInTheDocument()

    const picks = within(form.getByRole('group', { name: 'Recent and held' }))
    await userEvent.click(picks.getByRole('button', { name: /Nokia/ }))
    await userEvent.click(await screen.findByRole('button', { name: 'Change' }))

    expect(screen.getByLabelText('Find an instrument')).toHaveValue('')
    expect(screen.queryByRole('button', { name: /Nokia Oyj/ })).toBeNull()
  })

  it('offers a held instrument that has no trade yet', async () => {
    const calls = fakeApi({
      ...book(),
      'GET /portfolios/7/transactions': { body: [] },
      'GET /portfolios/7/holdings': {
        body: [
          {
            account_id: 11,
            currency: 'EUR',
            cash: '0',
            realized: '0',
            holdings: [
              {
                instrument_id: 4,
                quantity: '2',
                cost_basis: '20',
                average_cost: '10',
                lots: [],
              },
            ],
          },
        ],
      },
      'GET /instruments/4': { body: { ...NOKIA, id: 4, name: 'Nordea' } },
      'POST /portfolios/7/transactions': { body: { ...BUY, id: 23, instrument_id: 4 } },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(transactions.getByRole('button', { name: 'Add transaction' }))
    const form = within(await screen.findByRole('form', { name: 'Add transaction' }))
    const picks = within(form.getByRole('group', { name: 'Recent and held' }))
    await userEvent.click(picks.getByRole('button', { name: /Nordea/ }))
    expect(await screen.findByRole('button', { name: 'Change' })).toBeInTheDocument()

    await userEvent.type(form.getByLabelText('Units'), '1')
    await userEvent.type(form.getByLabelText('Price'), '10')
    await userEvent.click(form.getByRole('button', { name: 'Save' }))

    expect(await screen.findByText('Transaction recorded.')).toBeInTheDocument()
    expect(amount(calls, '/portfolios/7/transactions', 'POST')[0]?.body).toMatchObject({
      instrument_id: 4,
    })
  })

  it('records an unpaired transfer in with its price', async () => {
    const calls = fakeApi({
      ...book(),
      'GET /portfolios/7/transactions': { body: [] },
      'GET /portfolios/7/holdings': { body: [] },
      'GET /instruments/lookup': { body: { isin: null, results: [HIT] } },
      'POST /portfolios/7/transactions': { body: { ...DIVIDEND, id: 23 } },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(transactions.getByRole('button', { name: 'Add transaction' }))
    const form = within(await screen.findByRole('form', { name: 'Add transaction' }))
    await userEvent.selectOptions(await form.findByLabelText('Kind'), 'transfer_in')
    await userEvent.type(form.getByLabelText('Find an instrument'), 'Nokia')
    await userEvent.click(form.getByRole('button', { name: 'Search' }))
    await userEvent.click(await form.findByRole('button', { name: /Nokia Oyj/ }))
    await userEvent.type(form.getByLabelText('Units'), '5')
    await userEvent.type(await form.findByLabelText('Price'), '4.00')
    await userEvent.click(form.getByRole('button', { name: 'Save' }))

    expect(await screen.findByText('Transaction recorded.')).toBeInTheDocument()
    expect(amount(calls, '/portfolios/7/transactions', 'POST')[0]?.body).toEqual({
      account_id: 11,
      kind: 'transfer_in',
      date: expect.stringMatching(/^\d{4}-\d{2}-\d{2}$/),
      instrument_id: 3,
      quantity: '5',
      price: '4.00',
    })
  })

  it('searches on Enter without submitting the transaction form', async () => {
    const calls = fakeApi({
      ...book(),
      'GET /instruments/lookup': { body: { isin: null, results: [HIT] } },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(transactions.getByRole('button', { name: 'Add transaction' }))
    await userEvent.type(await screen.findByLabelText('Find an instrument'), 'Nokia{Enter}')

    expect(await screen.findByRole('button', { name: /Nokia Oyj/ })).toBeInTheDocument()
    expect(amount(calls, '/instruments/lookup')).toHaveLength(1)
    expect(amount(calls, '/portfolios/7/transactions', 'POST')).toHaveLength(0)
  })

  it('edits a stored transaction in place', async () => {
    const calls = fakeApi({
      ...book(),
      'PATCH /portfolios/7/transactions/21': { body: { ...BUY, price: '4.60' } },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(
      await transactions.findByRole('button', { name: `Edit buy of Nokia on ${editDate}` }),
    )
    // The account can move; the row keeps its currency when it does.
    expect(await screen.findByLabelText('Account')).toBeEnabled()
    // The day is typed and shown as DD/MM/YYYY.
    const editForm = within(await screen.findByRole('form', { name: 'Edit transaction' }))
    expect(editForm.getByLabelText('Date')).toHaveValue(editDate)
    const price = await screen.findByLabelText('Price')
    expect(price).toHaveValue('50')
    await userEvent.clear(price)
    await userEvent.type(price, '4.60')
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))

    expect(await screen.findByText('Transaction updated.')).toBeInTheDocument()
    expect(amount(calls, '/portfolios/7/transactions/21', 'PATCH')[0]?.body).toEqual({
      account_id: 11,
      kind: 'buy',
      date: '2026-11-20',
      instrument_id: 3,
      quantity: '10',
      price: '4.60',
      fee: '0',
      note: 'first',
    })
  })

  it('sends a typed day as YYYY-MM-DD', async () => {
    const calls = fakeApi({
      ...book(),
      'PATCH /portfolios/7/transactions/21': { body: { ...BUY, date: '2026-11-21' } },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(
      await transactions.findByRole('button', { name: `Edit buy of Nokia on ${editDate}` }),
    )
    const date = await screen.findByLabelText('Date')
    await userEvent.clear(date)
    await userEvent.type(date, '21/11/2026')
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))

    expect(await screen.findByText('Transaction updated.')).toBeInTheDocument()
    expect(amount(calls, '/portfolios/7/transactions/21', 'PATCH')[0]?.body).toMatchObject({
      date: '2026-11-21',
    })
  })

  it('refuses to save an incomplete day', async () => {
    const calls = fakeApi(book())
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(
      await transactions.findByRole('button', { name: `Edit buy of Nokia on ${editDate}` }),
    )
    const date = await screen.findByLabelText('Date')
    await userEvent.clear(date)
    await userEvent.type(date, '21/11')
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))

    expect(await screen.findByText('Enter the day as DD/MM/YYYY.')).toBeInTheDocument()
    expect(amount(calls, '/portfolios/7/transactions/21', 'PATCH')).toHaveLength(0)
  })

  it('states an incomplete day on submit without a blur', async () => {
    const calls = fakeApi(book())
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(
      await transactions.findByRole('button', { name: `Edit buy of Nokia on ${editDate}` }),
    )
    const date = await screen.findByLabelText('Date')
    await userEvent.clear(date)
    await userEvent.type(date, '21/11')
    fireEvent.submit(screen.getByRole('form', { name: 'Edit transaction' }))

    expect(await screen.findByText('Enter the day as DD/MM/YYYY.')).toBeInTheDocument()
    expect(amount(calls, '/portfolios/7/transactions/21', 'PATCH')).toHaveLength(0)
  })

  it('moves a stored transaction to another account', async () => {
    const broker = { ...ACCOUNT, id: 12, name: 'Broker' }
    const calls = fakeApi({
      ...book(),
      'GET /portfolios/7/accounts': { body: [ACCOUNT, broker] },
      'PATCH /portfolios/7/transactions/21': { body: { ...BUY, account_id: 12 } },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(
      await transactions.findByRole('button', { name: `Edit buy of Nokia on ${editDate}` }),
    )
    await userEvent.selectOptions(await screen.findByLabelText('Account'), '12')
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))

    expect(await screen.findByText('Transaction updated.')).toBeInTheDocument()
    expect(amount(calls, '/portfolios/7/transactions/21', 'PATCH')[0]?.body).toMatchObject({
      account_id: 12,
      instrument_id: 3,
    })
  })

  it('keeps a foreign row currency and its rate on a same-currency move', async () => {
    const broker = { ...ACCOUNT, id: 12, name: 'Broker' }
    const usdBuy = { ...BUY, currency: 'USD', fx_rate: '0.9' }
    const calls = fakeApi({
      ...book(),
      'GET /portfolios/7/accounts': { body: [ACCOUNT, broker] },
      'GET /portfolios/7/transactions': { body: [usdBuy] },
      'PATCH /portfolios/7/transactions/21': { body: usdBuy },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(
      await transactions.findByRole('button', { name: `Edit buy of Nokia on ${editDate}` }),
    )
    await userEvent.selectOptions(await screen.findByLabelText('Account'), '12')
    // The pair (EUR account, USD row) is unchanged, so the rate still applies.
    expect(await screen.findByLabelText('FX rate')).toHaveValue('0.9')
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))

    expect(await screen.findByText('Transaction updated.')).toBeInTheDocument()
    expect(amount(calls, '/portfolios/7/transactions/21', 'PATCH')[0]?.body).toMatchObject({
      account_id: 12,
      currency: 'USD',
      fx_rate: '0.9',
    })
  })

  it('clears the rate when a cross-currency move changes the pair', async () => {
    const dollars = { ...ACCOUNT, id: 12, name: 'US broker', currency: 'USD' }
    const poundBuy = { ...BUY, currency: 'GBP', fx_rate: '0.9' }
    const calls = fakeApi({
      ...book(),
      'GET /portfolios/7/accounts': { body: [ACCOUNT, dollars] },
      'GET /portfolios/7/transactions': { body: [poundBuy] },
      'PATCH /portfolios/7/transactions/21': { body: poundBuy },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(
      await transactions.findByRole('button', { name: `Edit buy of Nokia on ${editDate}` }),
    )
    await userEvent.selectOptions(await screen.findByLabelText('Account'), '12')
    // The pair changed from EUR/GBP to USD/GBP, so the old rate no longer applies.
    expect(await screen.findByLabelText('FX rate')).toHaveValue('')

    await userEvent.click(screen.getByRole('button', { name: 'Save' }))
    expect(
      await screen.findByText(
        'A transaction moved to an account in another currency needs the FX rate.',
      ),
    ).toBeInTheDocument()
    expect(amount(calls, '/portfolios/7/transactions/21', 'PATCH')).toHaveLength(0)

    await userEvent.type(screen.getByLabelText('FX rate'), '1.1')
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))

    expect(await screen.findByText('Transaction updated.')).toBeInTheDocument()
    expect(amount(calls, '/portfolios/7/transactions/21', 'PATCH')[0]?.body).toMatchObject({
      account_id: 12,
      currency: 'GBP',
      fx_rate: '1.1',
    })
  })

  it('asks for the FX rate when a move crosses currencies', async () => {
    const dollars = { ...ACCOUNT, id: 12, name: 'US broker', currency: 'USD' }
    const calls = fakeApi({
      ...book(),
      'GET /portfolios/7/accounts': { body: [ACCOUNT, dollars] },
      'PATCH /portfolios/7/transactions/21': { body: BUY },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(
      await transactions.findByRole('button', { name: `Edit buy of Nokia on ${editDate}` }),
    )
    await userEvent.selectOptions(await screen.findByLabelText('Account'), '12')
    expect(await screen.findByLabelText('FX rate')).toHaveValue('')

    await userEvent.click(screen.getByRole('button', { name: 'Save' }))
    expect(
      await screen.findByText(
        'A transaction moved to an account in another currency needs the FX rate.',
      ),
    ).toBeInTheDocument()
    expect(amount(calls, '/portfolios/7/transactions/21', 'PATCH')).toHaveLength(0)

    await userEvent.type(screen.getByLabelText('FX rate'), '0.9')
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))

    expect(await screen.findByText('Transaction updated.')).toBeInTheDocument()
    expect(amount(calls, '/portfolios/7/transactions/21', 'PATCH')[0]?.body).toMatchObject({
      account_id: 12,
      currency: 'EUR',
      fx_rate: '0.9',
    })
  })

  it('fills the form afresh when another row is chosen for editing', async () => {
    const calls = fakeApi({
      ...book(),
      'GET /portfolios/7/transactions': { body: [BUY, DIVIDEND] },
      'PATCH /portfolios/7/transactions/22': { body: DIVIDEND },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(
      await transactions.findByRole('button', { name: `Edit buy of Nokia on ${editDate}` }),
    )
    expect(await screen.findByLabelText('Price')).toHaveValue('50')

    await userEvent.click(
      await transactions.findByRole('button', {
        name: `Edit dividend of Nokia on ${dividendDate}`,
      }),
    )
    await screen.findByRole('form', { name: 'Edit transaction' })
    expect(await screen.findByLabelText('Amount')).toHaveValue('12')
    expect(screen.queryByLabelText('Price')).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))

    expect(amount(calls, '/portfolios/7/transactions/22', 'PATCH')).toHaveLength(1)
    expect(amount(calls, '/portfolios/7/transactions/21', 'PATCH')).toHaveLength(0)
  })

  it('adds an instrument Saffron does not know yet', async () => {
    const calls = fakeApi({
      ...book(),
      'GET /instruments/lookup': {
        body: { isin: 'FI0009000681', results: [{ ...HIT, instrument_id: null }] },
      },
      'POST /instruments': { body: NOKIA },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(transactions.getByRole('button', { name: 'Add transaction' }))
    await userEvent.type(await screen.findByLabelText('Find an instrument'), 'Nokia')
    await userEvent.click(screen.getByRole('button', { name: 'Search' }))
    await userEvent.click(await screen.findByRole('button', { name: /Nokia Oyj/ }))

    expect(await screen.findByRole('button', { name: 'Change' })).toBeInTheDocument()
    expect(amount(calls, '/instruments', 'POST')[0]?.body).toEqual({
      symbol: 'NOKIA.HE',
      provider: 'yahoo',
      isin: 'FI0009000681',
    })
  })

  it('drops the FX rate when the transaction stays in the account currency', async () => {
    const calls = fakeApi({
      ...book(),
      'POST /portfolios/7/transactions': { body: { ...DIVIDEND, id: 24 } },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(transactions.getByRole('button', { name: 'Add transaction' }))
    const form = within(await screen.findByRole('form', { name: 'Add transaction' }))
    await userEvent.selectOptions(await form.findByLabelText('Kind'), 'deposit')
    await userEvent.type(form.getByLabelText('Amount'), '5')
    await userEvent.type(form.getByLabelText('Currency'), 'USD')
    await userEvent.type(await form.findByLabelText('FX rate'), '0.9')
    await userEvent.clear(form.getByLabelText('Currency'))
    await userEvent.click(form.getByRole('button', { name: 'Save' }))

    expect(await screen.findByText('Transaction recorded.')).toBeInTheDocument()
    expect(amount(calls, '/portfolios/7/transactions', 'POST')[0]?.body).toEqual({
      account_id: 11,
      kind: 'deposit',
      date: expect.stringMatching(/^\d{4}-\d{2}-\d{2}$/),
      amount: '5',
    })
  })

  it('deletes a transaction after a confirmation', async () => {
    const calls = fakeApi({
      ...book(),
      'DELETE /portfolios/7/transactions/21': { status: 204 },
    })
    renderApp('/holdings')

    const transactions = await list()
    await userEvent.click(
      await transactions.findByRole('button', { name: `Delete buy of Nokia on ${editDate}` }),
    )
    await userEvent.click(
      screen.getByRole('button', { name: `Delete buy of Nokia on ${editDate}` }),
    )

    expect(await screen.findByText('Transaction deleted.')).toBeInTheDocument()
    expect(amount(calls, '/portfolios/7/transactions/21', 'DELETE')).toHaveLength(1)
  })

  it('hides the row actions of a closed account', async () => {
    fakeApi({
      ...book(),
      'GET /portfolios/7/accounts': { body: [{ ...ACCOUNT, closed_at: '2026-11-27T12:00:00Z' }] },
    })
    renderApp('/holdings')

    const transactions = await list()
    expect(await transactions.findByText(formatDate('2026-11-20'))).toBeInTheDocument()
    expect(transactions.queryByRole('button', { name: /^Edit / })).toBeNull()
    expect(transactions.queryByRole('button', { name: /^Delete / })).toBeNull()
  })
})
