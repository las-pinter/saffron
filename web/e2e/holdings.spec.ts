import { expect, test } from '@playwright/test'
import { expectNoSeriousViolations, signedIn, stubApi } from './support'

const PORTFOLIO = {
  id: 9,
  name: 'Household',
  base_currency: 'EUR',
  benchmark_instrument_id: null,
  role: 'owner',
  owner: { id: 1, username: 'las', display_name: 'Laszlo' },
  created_at: '2026-11-20T09:00:00Z',
  archived_at: null,
}

const ACCOUNT = {
  id: 11,
  name: 'OP book-entry',
  kind: 'book_entry',
  currency: 'EUR',
  institution: 'OP',
  created_at: '2026-11-20T09:00:00Z',
  closed_at: null,
}

const NOKIA = {
  id: 3,
  kind: 'stock',
  name: 'Nokia',
  isin: 'FI0009000681',
  currency: 'EUR',
  asset_class: 'equity',
  region: 'europe',
  created_at: '2026-11-20T09:00:00Z',
  listings: [],
  latest_price: {
    date: '2026-11-27',
    close: '4.50',
    currency: 'EUR',
    source: 'yahoo',
    as_of: '2026-11-27T16:30:00Z',
    checked_at: '2026-11-27T16:31:00Z',
    stale: false,
  },
  stand_in: { symbol: '^STOXX50E', chosen: false },
}

const BUY = {
  id: 31,
  account_id: 11,
  instrument_id: 3,
  kind: 'buy',
  date: '2026-11-27',
  quantity: '10',
  price: '4.50',
  amount: null,
  fee: '0',
  currency: 'EUR',
  fx_rate: null,
  note: null,
}

const EMPTY = { account_id: 11, currency: 'EUR', cash: '0', realized: '0', holdings: [] }

const FILLED = {
  account_id: 11,
  currency: 'EUR',
  cash: '0',
  realized: '0',
  holdings: [
    { instrument_id: 3, quantity: '10', cost_basis: '45', average_cost: '4.50', lots: [] },
  ],
}

const POSITIONS = {
  base_currency: 'EUR',
  as_of: '2026-11-27',
  total: '45',
  positions: [
    {
      account_id: 11,
      instrument_id: 3,
      instrument_name: 'Nokia',
      instrument_currency: 'EUR',
      quantity: '10',
      value: '45',
      weight_percent: '100',
      day_change_value: '0',
      day_change_percent: '0',
      cost_basis: '45',
      average_cost: '4.50',
      unrealised: '0',
      account_currency: 'EUR',
      average_cost_instrument: '4.50',
      latest_price: NOKIA.latest_price,
    },
  ],
  unpriced_instruments: [],
  unpriced_currencies: [],
}

const ODDS = {
  benchmark: 'iShares Core MSCI World',
  horizons: [
    {
      years: 1,
      periods: 251,
      positive_percent: '57.2',
      beat: { percent: '51.2', periods: 251 },
      fell_percent: '12.4',
      best_percent: '41.1',
      median_percent: '8.2',
      worst_percent: '-28.9',
      source: 'instrument',
      stand_in: null,
    },
    {
      years: 3,
      periods: 122,
      positive_percent: '61.4',
      beat: { percent: '52.1', periods: 122 },
      fell_percent: '18.7',
      best_percent: '72.3',
      median_percent: '19.5',
      worst_percent: '-31.2',
      source: 'instrument',
      stand_in: null,
    },
    {
      years: 5,
      periods: 372,
      positive_percent: '64.1',
      beat: { percent: '53', periods: 372 },
      fell_percent: '21.3',
      best_percent: '95.1',
      median_percent: '24.8',
      worst_percent: '-38.4',
      source: 'stand_in',
      stand_in: { symbol: '^STOXX50E', chosen: false },
    },
  ],
}

test('a buy is recorded and its holding shows the right value', async ({ page }) => {
  let bought = false
  await stubApi(page, {
    ...signedIn(),
    '/portfolios': { body: [PORTFOLIO] },
    '/portfolios/9/accounts': { body: [ACCOUNT] },
    'GET /portfolios/9/transactions': () => ({ body: bought ? [BUY] : [] }),
    'GET /portfolios/9/holdings': () => ({ body: [bought ? FILLED : EMPTY] }),
    'POST /portfolios/9/transactions': () => {
      bought = true
      return { status: 204 }
    },
    '/instruments/lookup': {
      body: {
        isin: null,
        results: [
          {
            provider: 'yahoo',
            symbol: 'NOKIA.HE',
            name: 'Nokia Oyj',
            kind: 'stock',
            exchange: 'Helsinki',
            instrument_id: 3,
          },
        ],
      },
    },
    '/instruments/3': { body: NOKIA },
  })
  await page.goto('/holdings')

  const positions = page.getByRole('region', { name: 'Positions' })
  await expect(positions.getByText('Nothing recorded yet')).toBeVisible()

  const transactions = page.getByRole('region', { name: 'Transactions' })
  await transactions.getByRole('button', { name: 'Add transaction' }).click()
  await expect(page.getByLabel('Date')).toHaveValue(/^\d{2}\/\d{2}\/\d{4}$/)
  await page.getByLabel('Find an instrument').fill('Nokia')
  await page.getByRole('button', { name: 'Search' }).click()
  await page.getByRole('button', { name: /Nokia Oyj/ }).click()
  await page.getByLabel('Units').fill('10')
  await page.getByLabel('Price').fill('4.50')
  await page.getByRole('button', { name: 'Save' }).click()

  await expect(page.getByText('Transaction recorded.')).toBeVisible()
  await expect(positions.getByText('Nokia')).toBeVisible()
  await expect(positions.getByText('10')).toBeVisible()
  // Ten units at the latest close of 4.50.
  await expect(positions.getByText(/€\s?45[.,]00/)).toBeVisible()
  await expectNoSeriousViolations(page)
})

test('a buy is added from the holding page with the instrument filled in', async ({ page }) => {
  const added = { ...BUY, id: 32, quantity: '2', price: '60' }
  let rows = [BUY]
  await stubApi(page, {
    ...signedIn(),
    '/portfolios': { body: [PORTFOLIO] },
    '/portfolios/9/accounts': { body: [ACCOUNT] },
    'GET /portfolios/9/transactions': () => ({ body: rows }),
    'POST /portfolios/9/transactions': () => {
      rows = [...rows, added]
      return { status: 204 }
    },
    '/portfolios/9/holdings': { body: [FILLED] },
    '/portfolios/9/positions': { body: POSITIONS },
    '/portfolios/9/alerts/rules': { body: [] },
    '/portfolios/9/alerts': { body: [] },
    '/portfolios/9/alerts/unread': { body: { count: 0 } },
    '/portfolios/9/calls': { body: { calls: [], calibration: [] } },
    '/portfolios/9/news': { body: [] },
    '/instruments/3': { body: NOKIA },
    '/instruments/3/prices': { body: [] },
    'GET /portfolios/9/instruments/3/odds': { body: ODDS },
  })
  await page.goto('/holdings/3')

  const transactions = page.getByRole('region', { name: 'Transactions' })
  await transactions.getByRole('button', { name: 'Add transaction' }).click()
  await expect(page.getByRole('button', { name: 'Change' })).toBeVisible()
  await expect(page.getByLabel('Account')).toHaveValue('11')

  await page.getByRole('textbox', { name: 'Units' }).fill('2')
  await page.getByRole('textbox', { name: 'Price' }).fill('60')
  await page.getByRole('button', { name: 'Save' }).click()

  await expect(page.getByText('Transaction recorded.')).toBeVisible()
  await expect(transactions.getByRole('cell', { name: '2', exact: true })).toBeVisible()
  await expectNoSeriousViolations(page)
})

test('the holding page shows data odds and the stand-in label', async ({ page }) => {
  await stubApi(page, {
    ...signedIn(),
    '/portfolios': { body: [PORTFOLIO] },
    '/portfolios/9/accounts': { body: [ACCOUNT] },
    '/portfolios/9/transactions': { body: [BUY] },
    '/portfolios/9/holdings': { body: [FILLED] },
    '/portfolios/9/positions': { body: POSITIONS },
    '/portfolios/9/alerts/rules': { body: [] },
    '/portfolios/9/alerts': { body: [] },
    '/portfolios/9/alerts/unread': { body: { count: 0 } },
    '/portfolios/9/calls': { body: { calls: [], calibration: [] } },
    '/portfolios/9/news': { body: [] },
    '/instruments/3': { body: NOKIA },
    '/instruments/3/prices': { body: [] },
    'GET /portfolios/9/instruments/3/odds': { body: ODDS },
  })
  await page.goto('/holdings/3')

  const odds = page.getByRole('region', { name: 'Data odds' })
  const fiveYears = odds.getByRole('region', { name: '5 years' })
  await expect(fiveYears.getByText('Periods', { exact: true })).toBeVisible()
  await expect(fiveYears.getByText('Based on ^STOXX50E, not this instrument.')).toBeVisible()
  await expect(odds.getByText(/Past periods, not a forecast\./)).toBeVisible()
  await expect(odds.getByText('Benchmark: iShares Core MSCI World')).toBeVisible()
  await expect(odds.getByLabel('Stand-in index')).toHaveValue('^STOXX50E')
  await expectNoSeriousViolations(page)
})
