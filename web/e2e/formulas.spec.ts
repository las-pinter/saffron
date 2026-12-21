import { expect, test } from '@playwright/test'
import {
  EMPTY_EXPOSURE,
  NO_RISK,
  NO_STRESS,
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
    date: '2026-11-25',
    close: '60',
    currency: 'EUR',
    source: 'yahoo',
    as_of: '2026-11-25T16:30:00Z',
    checked_at: '2026-11-25T16:31:00Z',
    stale: false,
  },
}

const BUY = {
  id: 21,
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
  cash: '500',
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

const PERFORMANCE = {
  from: '2026-01-01',
  to: '2026-11-25',
  base_currency: 'EUR',
  points: [
    { date: '2026-01-01', value: '1000', flow: '1000' },
    { date: '2026-11-25', value: '1100', flow: '0' },
  ],
  twr_percent: '10',
  xirr_percent: '8',
  day_change_value: '50',
  day_change_percent: '4.7619',
  benchmark_percent: '11.3',
  benchmark: { instrument_id: 4, points: [{ date: '2026-01-01', value: '100' }] },
  allocation: { asset_class: [], region: [] },
  unpriced_instruments: [],
  unpriced_currencies: [],
}

const POSITIONS = {
  base_currency: 'EUR',
  as_of: '2026-11-25',
  total: '1100',
  positions: [
    {
      account_id: 11,
      instrument_id: 3,
      instrument_name: 'Nokia',
      instrument_currency: 'EUR',
      quantity: '10',
      value: '600',
      weight_percent: '54.5454',
      day_change_value: '50',
      day_change_percent: '9.0909',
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

const METRIC = {
  id: 1,
  name: 'Cash share',
  scope: 'portfolio',
  expression: 'portfolio.cash_value / portfolio.total_value * 100',
  description: '',
  format: 'percent',
  show_as_metric: true,
  alert: null,
  values: [{ account_id: null, kind: 'number', text: '50', unavailable: null }],
  created_at: '2026-12-01T10:00:00Z',
  updated_at: '2026-12-01T10:00:00Z',
}

const ALERT_FORMULA = {
  id: 2,
  name: 'Cash watch',
  scope: 'portfolio',
  expression: 'portfolio.cash_value > 0',
  description: '',
  format: 'number',
  show_as_metric: false,
  alert: { rule_id: 9, enabled: true, grade: 'info' },
  values: [{ account_id: null, kind: 'boolean', text: 'true', unavailable: null }],
  created_at: '2026-12-01T10:05:00Z',
  updated_at: '2026-12-01T10:05:00Z',
}

test('creates a metric and a formula alert and sees both', async ({ page }) => {
  let formulas: unknown[] = []
  let created = 0
  await stubApi(page, {
    ...signedIn(),
    '/portfolios': { body: [PORTFOLIO] },
    '/portfolios/9/performance': { body: PERFORMANCE },
    '/portfolios/9/positions': { body: POSITIONS },
    '/portfolios/9/exposure': { body: EMPTY_EXPOSURE },
    '/portfolios/9/risk': { body: NO_RISK },
    '/portfolios/9/stress': { body: NO_STRESS },
    '/portfolios/9/accounts': { body: [ACCOUNT] },
    '/portfolios/9/holdings': { body: [STATE] },
    '/portfolios/9/transactions': { body: [BUY] },
    '/portfolios/9/alerts': { body: [] },
    '/portfolios/9/alerts/unread': { body: { count: 0 } },
    '/instruments/3': { body: NOKIA },
    'GET /portfolios/9/formulas': () => ({ body: formulas }),
    'GET /portfolios/9/formulas/schema': {
      body: {
        portfolio: { fields: ['portfolio.cash_value'], functions: ['abs(number)'] },
        holding: { fields: ['holding.quantity'], functions: ['abs(number)'] },
      },
    },
    'POST /portfolios/9/formulas': () => {
      created += 1
      formulas = created === 1 ? [METRIC] : [METRIC, ALERT_FORMULA]
      return { status: 201, body: formulas.at(-1) }
    },
    'POST /portfolios/9/formulas/preview': {
      body: { values: [{ account_id: null, kind: 'number', text: '50', unavailable: null }] },
    },
  })

  await page.goto('/')
  const section = page.getByRole('region', { name: 'Formulas' })
  await expect(section).toBeVisible()

  // A portfolio metric: name, expression, percent format, and a checked preview.
  await section.getByRole('button', { name: 'Add formula' }).click()
  const metricForm = page.getByRole('form', { name: 'New formula' })
  await metricForm.getByLabel('Name').fill('Cash share')
  await metricForm
    .getByLabel('Expression')
    .fill('portfolio.cash_value / portfolio.total_value * 100')
  await metricForm.getByLabel('Format').selectOption('percent')
  await metricForm.getByRole('button', { name: 'Preview' }).click()
  await expect(metricForm.getByRole('status')).toContainText(/50[.,]00%/)
  await metricForm.getByRole('button', { name: 'Save' }).click()

  await expect(section.getByText('Cash share')).toBeVisible()
  await expect(section.getByText(/50[.,]00%/)).toBeVisible()

  // An alert-only formula: no metric value, one alert rule.
  await section.getByRole('button', { name: 'Add formula' }).click()
  const alertForm = page.getByRole('form', { name: 'New formula' })
  await alertForm.getByLabel('Name').fill('Cash watch')
  await alertForm.getByLabel('Expression').fill('portfolio.cash_value > 0')
  await alertForm.getByLabel('Show as a metric').uncheck()
  await alertForm.getByLabel('Alert when true').check()
  await alertForm.getByRole('button', { name: 'Save' }).click()

  await expect(section.getByText('Cash watch')).toBeVisible()
  await expect(section.getByText('Alert', { exact: true })).toBeVisible()
  await expectNoSeriousViolations(page)
})
