import { expect, test } from '@playwright/test'
import {
  EMPTY_EXPOSURE,
  NO_ODDS,
  NO_REASON,
  NO_RISK,
  NO_STRESS,
  SELL_COST,
  expectNoSeriousViolations,
  signedIn,
  stubApi,
} from './support'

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
    close: '60',
    currency: 'EUR',
    source: 'yahoo',
    as_of: '2026-11-27T16:30:00Z',
    checked_at: '2026-11-27T16:31:00Z',
    stale: false,
  },
}

const BUY = {
  id: 31,
  account_id: 11,
  instrument_id: 3,
  kind: 'buy',
  date: '2026-11-20',
  quantity: '10',
  price: '50',
  amount: null,
  fee: '0',
  currency: 'EUR',
  fx_rate: null,
  note: null,
}

const STATE = {
  account_id: 11,
  currency: 'EUR',
  cash: '0',
  realized: '0',
  holdings: [
    {
      instrument_id: 3,
      quantity: '10',
      cost_basis: '500',
      average_cost: '50',
      lots: [{ acquired: '2026-11-20', quantity: '10', unit_cost: '50' }],
    },
  ],
}

const POSITIONS = {
  base_currency: 'EUR',
  as_of: '2026-11-27',
  total: '600',
  positions: [
    {
      account_id: 11,
      instrument_id: 3,
      instrument_name: 'Nokia',
      instrument_currency: 'EUR',
      quantity: '10',
      value: '600',
      weight_percent: '100',
      day_change_value: '100',
      day_change_percent: '20',
      cost_basis: '500',
      average_cost: '50',
      unrealised: '100',
      account_currency: 'EUR',
      average_cost_instrument: '50',
      latest_price: NOKIA.latest_price,
    },
  ],
  unpriced_instruments: [],
  unpriced_currencies: [],
}

const PRICES = [
  { date: '2026-01-05', close: '50', currency: 'EUR', source: 'test' },
  { date: '2026-11-27', close: '60', currency: 'EUR', source: 'test' },
]

const RULE = {
  id: 1,
  kind: 'price_above',
  instrument_id: 3,
  threshold: '55',
  enabled: true,
  grade: 'act',
  lower_grade: null,
  created_at: '2026-11-29T09:00:00Z',
  updated_at: '2026-11-29T09:00:00Z',
}

const ALERT = {
  id: 5,
  rule_id: 1,
  kind: 'price_above',
  portfolio_id: 9,
  instrument_id: 3,
  detail: null,
  instrument_name: 'Nokia',
  instrument_currency: 'EUR',
  value: '60',
  threshold: '55',
  fired_at: '2026-11-29T10:00:00Z',
  read_at: null,
  grade: 'act',
}

const LINE = 'Nokia is 60 EUR, above 55 EUR'

test('a rule created on the holding page fires into the inbox', async ({ page }) => {
  let rules: unknown[] = []
  let alerts: unknown[] = []
  await stubApi(page, {
    ...signedIn(),
    '/portfolios': { body: [PORTFOLIO] },
    '/portfolios/9/accounts': { body: [ACCOUNT] },
    '/portfolios/9/holdings': { body: [STATE] },
    '/portfolios/9/transactions': { body: [BUY] },
    '/portfolios/9/positions': { body: POSITIONS },
    '/portfolios/9/exposure': { body: EMPTY_EXPOSURE },
    '/portfolios/9/risk': { body: NO_RISK },
    '/portfolios/9/stress': { body: NO_STRESS },
    'GET /portfolios/9/alerts/rules': () => ({ body: rules }),
    'POST /portfolios/9/alerts/rules': () => {
      rules = [RULE]
      return { status: 204 }
    },
    'GET /portfolios/9/alerts': () => ({ body: alerts }),
    'GET /portfolios/9/alerts/unread': () => ({ body: { count: alerts.length } }),
    'POST /portfolios/9/alerts/run': () => {
      // The one rule watches for a close above 55, and the fixture close is 60.
      alerts = [ALERT]
      return { body: { fired: 1 } }
    },
    '/instruments/3': { body: NOKIA },
    '/instruments/3/prices': { body: PRICES },
    'GET /portfolios/9/instruments/3/odds': { body: NO_ODDS },
    'GET /portfolios/9/instruments/3/reason': { body: NO_REASON },
    'GET /portfolios/9/instruments/3/sell-cost': { body: SELL_COST },
  })

  await page.goto('/holdings/3')
  const card = page.getByRole('region', { name: 'Alert rules' })
  await card.getByLabel('Threshold').fill('55')
  await card.getByRole('button', { name: 'Add rule' }).click()
  await expect(card.getByText('Price above')).toBeVisible()
  await expect(card.getByText('55 EUR', { exact: false })).toBeVisible()

  await page.getByLabel('Alerts, 0 unread').click()
  await page.getByRole('button', { name: 'Check now' }).click()

  await expect(page.getByLabel('Alerts, 1 unread')).toBeVisible()
  await expect(page.getByText(LINE)).toBeVisible()
  await expectNoSeriousViolations(page)
})
