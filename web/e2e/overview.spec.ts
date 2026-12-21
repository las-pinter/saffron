import { expect, test } from '@playwright/test'
import { formatMoney, formatQuantity } from '../src/lib/book'
import {
  formatDate,
  formatPercent,
  formatPointGap,
  formatPoints,
  formatShare,
} from '../src/lib/format'
import {
  NO_ODDS,
  NO_REASON,
  RISK,
  STRESS,
  SCAN,
  expectNoSeriousViolations,
  signedIn,
  stubApi,
} from './support'

/** One weekly review: the largest holding turned red and one alert fired. */
const REVIEW = {
  week: '2026-11-22',
  facts: {
    as_of: '2026-11-22',
    since: '2026-11-15',
    figures: [
      {
        key: 'largest_holding',
        unit: 'percent',
        value: '50',
        level: 'red',
        before_value: '25',
        before_level: 'amber',
      },
    ],
    exposure: [{ dimension: 'region', key: 'europe', percent: '80', before_percent: '70' }],
    alerts: [{ kind: 'market_fall', grade: 'act', count: 1 }],
  },
  note: 'The largest holding grew past its red line.',
  model: 'mock-model',
  created_at: '2026-11-22T20:30:00Z',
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
  listings: [
    {
      provider: 'yahoo',
      symbol: 'NOKIA.HE',
      exchange: 'Helsinki',
      currency: 'EUR',
      is_primary: true,
    },
  ],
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

const DIVIDEND = {
  id: 22,
  account_id: 11,
  instrument_id: 3,
  kind: 'dividend',
  date: '2026-11-21',
  quantity: null,
  price: null,
  amount: '12',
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
    { date: '2026-11-24', value: '1050', flow: '0' },
    { date: '2026-11-25', value: '1100', flow: '0' },
  ],
  twr_percent: '10',
  xirr_percent: '8',
  day_change_value: '50',
  day_change_percent: '4.7619',
  benchmark_percent: '11.3',
  benchmark: {
    instrument_id: 4,
    points: [
      { date: '2026-01-01', value: '100' },
      { date: '2026-11-25', value: '111.3' },
    ],
  },
  allocation: {
    asset_class: [
      {
        key: 'equity',
        value: '600',
        weight_percent: '54.5454',
        target_percent: '70',
        drift_pp: '-15.4546',
      },
      {
        key: 'cash',
        value: '500',
        weight_percent: '45.4545',
        target_percent: null,
        drift_pp: null,
      },
    ],
    region: [
      {
        key: 'europe',
        value: '600',
        weight_percent: '54.5454',
        target_percent: null,
        drift_pp: null,
      },
      {
        key: 'global',
        value: '500',
        weight_percent: '45.4545',
        target_percent: null,
        drift_pp: null,
      },
    ],
  },
  unpriced_instruments: [],
  unpriced_currencies: [],
}

const POSITIONS = {
  base_currency: 'EUR',
  as_of: '2026-11-25',
  total: '1100',
  cash_value: '500',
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

const PRICES = [
  { date: '2026-01-05', close: '50', currency: 'EUR', source: 'test' },
  { date: '2026-11-25', close: '60', currency: 'EUR', source: 'test' },
]

/** The exposure map of the fixture portfolio. */
const EXPOSURE = {
  base_currency: 'EUR',
  total: '1200',
  asset_classes: [{ key: 'equity', percent: '100' }],
  regions: [
    { key: 'north_america', percent: '60' },
    { key: 'europe', percent: '40' },
  ],
  sectors: [
    { key: 'technology', percent: '70' },
    { key: 'unknown', percent: '30' },
  ],
  currencies: [
    { key: 'USD', percent: '60' },
    { key: 'EUR', percent: '40' },
  ],
  companies: [{ name: 'Apple Inc.', percent: '6.5' }],
  not_broken_down: [{ instrument_id: 3, name: 'Nokia', percent: '40' }],
  unpriced_currencies: [],
}

/** The API of the filled fixture portfolio. */
function overviewStubs() {
  return {
    ...signedIn(),
    '/portfolios': { body: [PORTFOLIO] },
    '/portfolios/9/performance': { body: PERFORMANCE },
    '/portfolios/9/positions': { body: POSITIONS },
    '/portfolios/9/accounts': { body: [ACCOUNT] },
    '/portfolios/9/holdings': { body: [STATE] },
    '/portfolios/9/transactions': { body: [BUY, DIVIDEND] },
    '/portfolios/9/formulas': { body: [] },
    '/instruments/3': { body: NOKIA },
    '/instruments/3/prices': { body: PRICES },
    'GET /portfolios/9/instruments/3/odds': { body: NO_ODDS },
    'GET /portfolios/9/instruments/3/reason': { body: NO_REASON },
    '/portfolios/9/exposure': { body: EXPOSURE },
    '/portfolios/9/risk': { body: RISK },
    '/portfolios/9/stress': { body: STRESS },
    '/portfolios/9/scan': { body: SCAN },
    '/portfolios/9/reviews': { body: [REVIEW] },
  }
}

test('the filled overview has no serious violations in the light theme', async ({ page }) => {
  await page.addInitScript(() => window.localStorage.setItem('saffron.theme', 'light'))
  await stubApi(page, overviewStubs())
  await page.goto('/')

  await expect(page.getByRole('heading', { name: 'Overview' })).toBeVisible()
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light')
  await expectNoSeriousViolations(page)

  // The world-event card renders its stored scan: the event, its tags, and the
  // holding it touches with its share.
  const world = page.getByRole('region', { name: 'World events' })
  await expect(world.getByText('New tariffs on machinery')).toBeVisible()
  await expect(world.getByText('Europe · industrials · eur')).toBeVisible()
  await expect(world.getByText(`Nokia (${formatShare('40')} of the portfolio)`)).toBeVisible()
  await expect(world.getByRole('button', { name: 'Confirm for Nokia' })).toBeVisible()
  await expectNoSeriousViolations(page)

  // The holding detail is a page of its own and is checked in this theme too.
  await page.getByRole('region', { name: 'Holdings' }).getByRole('link', { name: 'Nokia' }).click()
  await expect(page.getByRole('heading', { name: 'Nokia' })).toBeVisible()
  await expectNoSeriousViolations(page)
})

test('every overview figure equals the API value', async ({ page }) => {
  await stubApi(page, overviewStubs())
  await page.goto('/')

  await expect(page.getByRole('heading', { name: 'Overview' })).toBeVisible()
  await expect(
    page.getByText(`Household · valued at the ${formatDate(POSITIONS.as_of)} close`),
  ).toBeVisible()
  const worth = page.getByRole('region', { name: 'Portfolio value' })
  await expect(worth.getByText(formatMoney(POSITIONS.total, 'EUR'))).toBeVisible()
  await expect(
    worth.getByText(`Holdings ${formatMoney('600', 'EUR')} · Cash ${formatMoney('500', 'EUR')}`),
  ).toBeVisible()
  await expect(worth.getByText(formatMoney(PERFORMANCE.day_change_value, 'EUR'))).toBeVisible()
  await expect(worth.getByText(formatPercent(PERFORMANCE.day_change_percent))).toBeVisible()
  await expect(worth.getByText(formatPercent(PERFORMANCE.twr_percent))).toBeVisible()
  await expect(worth.getByText(formatPercent(PERFORMANCE.xirr_percent))).toBeVisible()
  await expect(worth.getByText('TWR, range')).toBeVisible()
  await expect(worth.getByText('XIRR, range')).toBeVisible()
  await expect(worth.getByText(formatPoints('-1.3'))).toBeVisible()

  const holdings = page.getByRole('region', { name: 'Holdings' })
  const row = POSITIONS.positions[0]!
  await expect(holdings.getByText(formatMoney(row.value, 'EUR'))).toBeVisible()
  await expect(holdings.getByText(formatMoney(row.day_change_value ?? '0', 'EUR'))).toBeVisible()
  await expect(holdings.getByText(formatPercent(row.day_change_percent))).toBeVisible()
  await expect(holdings.getByText(ACCOUNT.name)).toBeVisible()
  await expect(worth.getByText('Portfolio', { exact: true })).toBeVisible()
  await expect(worth.getByText('Benchmark', { exact: true })).toBeVisible()
  await expect(holdings.getByText(formatShare(row.weight_percent))).toBeVisible()

  const exposure = page.getByRole('region', { name: 'Exposure' })
  await expect(exposure.getByText('By region')).toBeVisible()
  await expect(exposure.getByText('Apple Inc.')).toBeVisible()
  await expect(exposure.getByText(/Not broken down: Nokia/)).toBeVisible()

  // Each risk figure shows its value and a colour word, and notes its lines.
  const risk = page.getByRole('region', { name: 'Risk' })
  await expect(risk.getByText('Largest holding')).toBeVisible()
  await expect(risk.getByText(formatShare('50'))).toBeVisible()
  await expect(risk.getByText('Red', { exact: true })).toBeVisible()
  await expect(risk.getByText(formatPointGap('3'))).toBeVisible()
  await risk.getByRole('button', { name: 'About Fall from a peak, five years' }).click()
  await expect(risk.getByRole('note')).toContainText("These are this portfolio's own lines.")
  await page.keyboard.press('Escape')
  // A percentage-point figure's lines read as magnitudes, not as changes.
  await risk.getByRole('button', { name: 'About Equity above target' }).click()
  await expect(risk.getByRole('note')).toContainText('Amber from 5 pp, red from 10 pp.')
  await page.keyboard.press('Escape')

  // The weekly review compares each figure with last week and carries its note.
  const review = page.getByRole('region', { name: 'Weekly review' })
  await expect(review.getByText(`Week ending ${formatDate(REVIEW.week)}`)).toBeVisible()
  await expect(
    review.getByText(`last week ${formatShare('25', 4)}, Amber`, { exact: true }),
  ).toBeVisible()
  await expect(review.getByText('Market fall, act: 1')).toBeVisible()
  await expect(
    review.getByText('Written by mock-model. Speculation, not a forecast.'),
  ).toBeVisible()

  // The stress tests give each crisis's change and the labels its figures rest on.
  const stress = page.getByRole('region', { name: 'Stress tests' })
  await expect(stress.getByText(/Financial crisis, 2008/)).toBeVisible()
  await expect(stress.getByText(formatMoney('-700', 'EUR'))).toBeVisible()
  await expect(stress.getByText(formatPercent('-35'))).toBeVisible()
  await expect(stress.getByText(/Based on an index, not the holding: Nokia/)).toBeVisible()
  await expect(stress.getByText(/No history to measure: Deep Fund/)).toBeVisible()

  const allocation = page.getByRole('region', { name: 'Allocation vs target' })
  await expect(allocation.getByText('Equities')).toBeVisible()
  const bars = allocation.getByRole('list')
  await expect(bars.getByText(formatShare('54.5454'))).toBeVisible()
  await expect(bars.getByText(formatShare('70'))).toBeVisible()
  await expect(allocation.getByText(/Regions: .*Europe 54\.55.*Global 45\.45/)).toBeVisible()

  await expectNoSeriousViolations(page)

  // The row leads to the holding, whose figures also come from the API.
  await holdings.getByRole('link', { name: 'Nokia' }).click()
  await expect(page.getByRole('heading', { name: 'Nokia' })).toBeVisible()
  await expect(page.getByText(formatMoney(NOKIA.latest_price.close, 'EUR'))).toBeVisible()
  await expect(page.getByText(`Your average cost ${formatMoney('50', 'EUR')}`)).toBeVisible()
  await expect(page.getByText('Buys')).toBeVisible()

  const lots = page.getByRole('region', { name: 'Purchase lots' })
  await expect(lots.getByRole('cell', { name: formatMoney('50', 'EUR') })).toBeVisible()
  await expect(lots.getByRole('cell', { name: formatQuantity('10') })).toBeVisible()
  const stats = page.getByRole('region', { name: 'Your position' })
  await expect(stats.getByText(formatQuantity(row.quantity), { exact: true })).toBeVisible()
  await expect(stats.getByText(formatMoney(row.value, 'EUR'))).toBeVisible()
  await expect(stats.getByText(formatShare(row.weight_percent))).toBeVisible()
  await expect(stats.getByText(formatMoney(row.unrealised ?? '0', 'EUR'))).toBeVisible()
  await expect(page.getByRole('group', { name: /Nokia price/ })).toBeVisible()
  await expectNoSeriousViolations(page)
})

test('a figure explains itself in a popover', async ({ page }) => {
  await stubApi(page, overviewStubs())
  await page.goto('/')

  const worth = page.getByRole('region', { name: 'Portfolio value' })
  await worth.getByRole('button', { name: 'About TWR, range' }).click()
  const note = page.getByRole('note')
  await expect(note).toBeVisible()
  await expect(note).toContainText('Time-weighted return over the selected range.')
  await expectNoSeriousViolations(page)

  await page.keyboard.press('Escape')
  await expect(note).toBeHidden()

  // The holdings header's explanation is fixed-positioned, so the table's scroll box cannot clip it.
  const holdings = page.getByRole('region', { name: 'Holdings' })
  await holdings.getByRole('button', { name: 'About Weight' }).click()
  await expect(page.getByRole('note')).toContainText('share of the portfolio value')
})

test('a book without counted cash shows its holdings as the value, with no overdraft', async ({
  page,
}) => {
  // What the server answers for an account whose cash does not count: a buy
  // with no deposit leaves the value at the holdings and the counted cash at zero.
  const stubs = overviewStubs()
  stubs['/portfolios/9/accounts'] = { body: [{ ...ACCOUNT, tracks_cash: false }] }
  stubs['/portfolios/9/positions'] = {
    body: { ...POSITIONS, total: '600', cash_value: '0' },
  }
  await stubApi(page, stubs)
  await page.goto('/')

  const value = page.getByRole('region', { name: 'Portfolio value' })
  await expect(value.getByText(formatMoney('600', 'EUR'), { exact: true })).toBeVisible()
  await expect(value.getByText(/Counted cash is overdrawn/)).toHaveCount(0)
  await expect(value.getByText(/Holdings .* · Cash/)).toHaveCount(0)
})
