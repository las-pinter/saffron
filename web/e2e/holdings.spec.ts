import { expect, test } from '@playwright/test'
import { formatMoney } from '../src/lib/book'
import {
  EMPTY_EXPOSURE,
  NO_REASON,
  NO_RISK,
  NO_STRESS,
  SELL_COST,
  expectNoSeriousViolations,
  signedIn,
  stubApi,
} from './support'

/** A figure as the page prints it. */
function money(value: string) {
  return new RegExp(formatMoney(value, 'EUR').replace(/[.*+?^${}()|[\]\\]/g, '\\$&'))
}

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
  tracks_cash: true,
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

const OUTLOOK = {
  id: 41,
  instrument_id: 3,
  instrument_name: 'Nokia',
  risks: ['Rates stay high', 'The euro strengthens'],
  bull: 'Orders keep growing and the margin holds.',
  base: 'The price stays in its recent range.',
  bear: 'Demand falls and margins compress.',
  price: '60',
  price_date: '2025-11-25',
  currency: 'EUR',
  benchmark_name: 'iShares Core MSCI World',
  stand_in_symbol: null,
  asked_at: '2025-11-25T10:00:00Z',
  asked_on: '2025-11-25',
  model: 'gpt-4.1',
  horizons: [
    {
      years: 1,
      positive: 0.62,
      beats_benchmark: 0.55,
      falls_20: 0.18,
      score: {
        as_of: '2026-11-25',
        instrument_percent: '20',
        benchmark_percent: '10',
        ai: { positive: 0.01, beats_benchmark: 0.36, falls_20: 0.64 },
        data: { positive: 0.16, beats_benchmark: 0.25, falls_20: 0.49 },
      },
    },
    { years: 3, positive: 0.66, beats_benchmark: 0.5, falls_20: 0.3, score: null },
    { years: 5, positive: 0.7, beats_benchmark: 0.52, falls_20: 0.4, score: null },
  ],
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
    '/portfolios/9/exposure': { body: EMPTY_EXPOSURE },
    '/portfolios/9/risk': { body: NO_RISK },
    '/portfolios/9/stress': { body: NO_STRESS },
    '/portfolios/9/alerts/rules': { body: [] },
    '/portfolios/9/alerts': { body: [] },
    '/portfolios/9/alerts/unread': { body: { count: 0 } },
    '/portfolios/9/calls': { body: { calls: [], calibration: [] } },
    '/portfolios/9/news': { body: [] },
    '/instruments/3': { body: NOKIA },
    '/instruments/3/prices': { body: [] },
    'GET /portfolios/9/instruments/3/odds': { body: ODDS },
    'GET /portfolios/9/instruments/3/reason': { body: NO_REASON },
    'GET /portfolios/9/instruments/3/sell-cost': { body: SELL_COST },
  })
  await page.goto('/holdings/3')

  const transactions = page.getByRole('region', { name: 'Transactions' })
  await transactions.getByRole('button', { name: 'Add transaction' }).click()
  await expect(page.getByRole('button', { name: 'Change' })).toBeVisible()
  await expect(page.getByLabel('Account')).toHaveValue('11')

  await page.getByRole('textbox', { name: 'Units', exact: true }).fill('2')
  await page.getByRole('textbox', { name: 'Price', exact: true }).fill('60')
  await page.getByRole('button', { name: 'Save' }).click()

  await expect(page.getByText('Transaction recorded.')).toBeVisible()
  await expect(transactions.getByRole('cell', { name: '2', exact: true })).toBeVisible()
  await expectNoSeriousViolations(page)
})

test('the holding page shows what selling would cost', async ({ page }) => {
  await stubApi(page, {
    ...signedIn(),
    '/portfolios': { body: [PORTFOLIO] },
    '/portfolios/9/accounts': { body: [ACCOUNT] },
    '/portfolios/9/transactions': { body: [BUY] },
    '/portfolios/9/holdings': { body: [FILLED] },
    '/portfolios/9/positions': { body: POSITIONS },
    '/portfolios/9/exposure': { body: EMPTY_EXPOSURE },
    '/portfolios/9/alerts/rules': { body: [] },
    '/portfolios/9/alerts': { body: [] },
    '/portfolios/9/alerts/unread': { body: { count: 0 } },
    '/portfolios/9/calls': { body: { calls: [], calibration: [] } },
    '/portfolios/9/news': { body: [] },
    '/instruments/3': { body: NOKIA },
    '/instruments/3/prices': { body: [] },
    'GET /portfolios/9/instruments/3/odds': { body: ODDS },
    'GET /portfolios/9/instruments/3/reason': { body: NO_REASON },
    'GET /portfolios/9/instruments/3/sell-cost': { body: SELL_COST },
  })
  await page.goto('/holdings/3')

  const card = page.getByRole('region', { name: 'What would selling cost?' })
  await expect(card.getByText(money('600'))).toBeVisible()
  await expect(card.getByText(money('300'))).toBeVisible()
  await expect(card.getByText(money('299'))).toBeVisible()
  await expect(card.getByText('Tax it adds to the year')).toBeVisible()
  await expect(
    card.getByText('The 1,000 euro small-disposal tests leave this sale out of the year.'),
  ).toBeVisible()
  await expect(card.getByText('Priced for today, 25/11/2026.')).toBeVisible()
  await expectNoSeriousViolations(page)

  // The sale form's live preview passes the same accessibility check.
  const transactions = page.getByRole('region', { name: 'Transactions' })
  await transactions.getByRole('button', { name: 'Add transaction' }).click()
  await page.getByLabel('Kind').selectOption('sell')
  await page.getByRole('textbox', { name: 'Units', exact: true }).fill('6')
  await page.getByRole('textbox', { name: 'Price', exact: true }).fill('100')
  const preview = page.getByRole('region', { name: 'What this sale would cost' })
  await expect(preview.getByText(money('600'))).toBeVisible()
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
    '/portfolios/9/exposure': { body: EMPTY_EXPOSURE },
    '/portfolios/9/alerts/rules': { body: [] },
    '/portfolios/9/alerts': { body: [] },
    '/portfolios/9/alerts/unread': { body: { count: 0 } },
    '/portfolios/9/calls': { body: { calls: [], calibration: [] } },
    '/portfolios/9/news': { body: [] },
    '/instruments/3': { body: NOKIA },
    '/instruments/3/prices': { body: [] },
    'GET /portfolios/9/instruments/3/odds': { body: ODDS },
    'GET /portfolios/9/instruments/3/reason': { body: NO_REASON },
    'GET /portfolios/9/instruments/3/sell-cost': { body: SELL_COST },
  })
  await page.goto('/holdings/3')

  const odds = page.getByRole('region', { name: 'Data odds' })
  const fiveYears = odds.getByRole('region', { name: '5 years' })
  await expect(fiveYears.getByText('Periods', { exact: true })).toBeVisible()
  await expect(fiveYears.getByText('Based on ^STOXX50E, not this instrument.')).toBeVisible()
  await expect(odds.getByText(/Past periods, not a forecast\./)).toBeVisible()
  await expect(odds.getByText('Benchmark: iShares Core MSCI World')).toBeVisible()
  await expect(odds.getByLabel('Stand-in index')).toHaveValue('^STOXX50E')

  // The reason sits above the odds: a holding with none offers the editor.
  const reason = page.getByRole('region', { name: 'Why I hold this' })
  await expect(reason.getByText('No reason written yet.')).toBeVisible()
  await expect(reason.getByRole('button', { name: 'Write a reason' })).toBeVisible()
  await expectNoSeriousViolations(page)
})

test('the holding page shows the outlook with its scored chances', async ({ page }) => {
  await stubApi(page, {
    ...signedIn(),
    '/portfolios': { body: [PORTFOLIO] },
    '/portfolios/9/accounts': { body: [ACCOUNT] },
    '/portfolios/9/transactions': { body: [BUY] },
    '/portfolios/9/holdings': { body: [FILLED] },
    '/portfolios/9/positions': { body: POSITIONS },
    '/portfolios/9/exposure': { body: EMPTY_EXPOSURE },
    '/portfolios/9/alerts/rules': { body: [] },
    '/portfolios/9/alerts': { body: [] },
    '/portfolios/9/alerts/unread': { body: { count: 0 } },
    '/portfolios/9/calls': { body: { calls: [], calibration: [] } },
    '/portfolios/9/news': { body: [] },
    '/instruments/3': { body: NOKIA },
    '/instruments/3/prices': { body: [] },
    'GET /portfolios/9/instruments/3/odds': { body: ODDS },
    'GET /portfolios/9/instruments/3/reason': { body: NO_REASON },
    'GET /portfolios/9/instruments/3/sell-cost': { body: SELL_COST },
    'GET /portfolios/9/instruments/3/outlook': { body: OUTLOOK },
  })
  await page.goto('/holdings/3')

  const outlook = page.getByRole('region', { name: 'Outlook' })
  await expect(outlook.getByText('Speculation, not a forecast.')).toBeVisible()
  await expect(outlook.getByText('Orders keep growing and the margin holds.')).toBeVisible()
  await expect(outlook.getByText('Rates stay high')).toBeVisible()
  await expect(
    outlook.getByText('Model Brier: 0.010 above zero, 0.360 beats, 0.640 falls.'),
  ).toBeVisible()
  await expect(
    outlook.getByText('Unscored: this horizon has not passed, or no close near its end was found.'),
  ).toHaveCount(2)
  await expect(outlook.getByRole('button', { name: 'Ask again' })).toBeVisible()
  await expectNoSeriousViolations(page)
})
