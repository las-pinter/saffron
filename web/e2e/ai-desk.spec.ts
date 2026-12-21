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

const DIGEST = {
  day: '2026-11-27',
  text: 'A calm morning for the book.\nNokia carried the day.',
  model: 'claude-sonnet-5-5',
  created_at: '2026-11-27T05:00:00Z',
}

const EARLIER = {
  day: '2026-11-26',
  text: 'Quiet, with one alert.',
  model: 'claude-sonnet-5-5',
  created_at: '2026-11-26T05:00:00Z',
}

const CALL = {
  id: 1,
  instrument_id: 3,
  instrument_name: 'Nokia',
  direction: 'buy',
  confidence: 'high',
  reasons: ['The order book is full.'],
  invalidation: 'A close below the average cost.',
  data_used: ['Prices to yesterday.'],
  price: '60',
  price_date: '2026-11-27',
  currency: 'EUR',
  benchmark_name: 'iShares Core MSCI World',
  called_at: '2026-11-26T10:00:00Z',
  model: 'claude-sonnet-5-5',
  scores: [
    {
      months: 1,
      instrument_percent: '5',
      benchmark_percent: '1',
      difference: '4',
      correct: true,
      as_of: '2026-11-27',
    },
  ],
}

const CALIBRATION = [
  { confidence: 'high', scored: 2, correct: 2, hit_percent: '100' },
  { confidence: 'medium', scored: 4, correct: 2, hit_percent: '50' },
  { confidence: 'low', scored: 0, correct: 0, hit_percent: null },
]

const STATUS = {
  configured: true,
  provider: 'anthropic',
  model: 'claude-sonnet-5-5',
  cap_eur: '10',
  spent_eur: '3.4',
  privacy: false,
  web_search: false,
  web_search_available: true,
  endpoint_error: null,
}

const POSITIONS = {
  base_currency: 'EUR',
  as_of: '2026-11-27',
  total: '1000',
  positions: [
    {
      account_id: 11,
      instrument_id: 3,
      instrument_name: 'Nokia',
      instrument_currency: 'EUR',
      quantity: '10',
      value: '600',
      weight_percent: '60',
      day_change_value: '50',
      day_change_percent: '5',
      cost_basis: '500',
      average_cost: '50',
      unrealised: '100',
      account_currency: 'EUR',
      average_cost_instrument: '50',
      latest_price: null,
    },
  ],
  unpriced_instruments: [],
  unpriced_currencies: [],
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
  latest_price: null,
}

const STATE = {
  account_id: 11,
  holdings: [{ instrument_id: 3, quantity: '10', lots: [] }],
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

const deskStubs = {
  ...signedIn(),
  '/portfolios': { body: [PORTFOLIO] },
  '/portfolios/9/digest': { body: DIGEST },
  '/portfolios/9/digest/history': { body: [DIGEST, EARLIER] },
  '/portfolios/9/calls': { body: { calls: [CALL], calibration: CALIBRATION } },
  '/portfolios/9/positions': { body: POSITIONS },
  '/ai/status': { body: STATUS },
  'POST /portfolios/9/ask': {
    body: { answer: 'You hold 10 Nokia shares.', tools: ['portfolio_summary'], sources: [] },
  },
}

test('the AI desk shows the digest, the calls, the record, and the spend', async ({ page }) => {
  await stubApi(page, deskStubs)
  await page.goto('/ai')

  await expect(page.getByRole('heading', { name: 'AI desk' })).toBeVisible()
  await expect(page.getByText('A calm morning for the book.')).toBeVisible()
  await expect(page.getByRole('link', { name: 'Nokia' })).toHaveAttribute('href', '/holdings/3')
  await expect(page.getByText('After 1 month', { exact: true })).toBeVisible()
  await expect(page.getByRole('region', { name: 'Track record' })).toContainText('100%')
  await expect(page.getByRole('region', { name: 'AI spend' })).toContainText('€3.40')
  await page.getByText('Previous briefs').click()
  await expect(page.getByText('Quiet, with one alert.')).toBeVisible()

  await page.getByRole('textbox', { name: 'Ask about your portfolio' }).fill('How much Nokia?')
  await page.getByRole('button', { name: 'Ask' }).click()
  await expect(page.getByText('You hold 10 Nokia shares.')).toBeVisible()
  await expect(page.getByText('Read: portfolio_summary')).toBeVisible()

  await expectNoSeriousViolations(page)
})

test('a searched answer lists its sources', async ({ page }) => {
  await stubApi(page, {
    ...deskStubs,
    '/ai/status': { body: { ...STATUS, web_search: true } },
    'POST /portfolios/9/ask': {
      body: {
        answer: 'Nokia won an order, says the page.',
        tools: ['web_search'],
        sources: ['https://example.test/nokia'],
      },
    },
  })
  await page.goto('/ai')

  await page.getByRole('textbox', { name: 'Ask about your portfolio' }).fill('What is Nokia doing?')
  await page.getByRole('checkbox', { name: 'Search the web for this question' }).check()
  await page.getByRole('button', { name: 'Ask' }).click()

  await expect(page.getByText('Nokia won an order, says the page.')).toBeVisible()
  await expect(page.getByRole('link', { name: 'https://example.test/nokia' })).toBeVisible()

  await expectNoSeriousViolations(page)
})

test('the holding page shows the AI card and asks for a call', async ({ page }) => {
  let calls: unknown[] = [CALL]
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
    'GET /portfolios/9/calls': () => ({ body: { calls, calibration: [] } }),
    'POST /portfolios/9/instruments/3/call': () => {
      const fresh = { ...CALL, id: 2, direction: 'sell', confidence: 'medium', scores: [] }
      calls = [fresh, ...calls]
      return { body: fresh }
    },
    '/portfolios/9/news': {
      body: [
        {
          id: 1,
          source: 'nasdaq',
          source_id: null,
          url: 'https://example.test/order',
          title: 'Nokia wins an order',
          summary: null,
          category: null,
          publisher: null,
          published_at: '2026-11-27T09:00:00Z',
          instruments: [{ id: 3, name: 'Nokia' }],
          analysis: {
            summary: 'The order lifts the outlook.',
            sentiment: 'positive',
            impact: 5,
            confidence: 'high',
            model: 'claude-sonnet-5-5',
            created_at: '2026-11-27T10:00:00Z',
          },
        },
      ],
    },
    '/instruments/3': { body: NOKIA },
    '/instruments/3/prices': { body: [] },
    'GET /portfolios/9/instruments/3/odds': { body: NO_ODDS },
    'GET /portfolios/9/instruments/3/reason': { body: NO_REASON },
    'GET /portfolios/9/instruments/3/sell-cost': { body: SELL_COST },
  })

  await page.goto('/holdings/3')
  await expect(page.getByText('Not enough history for this horizon yet.').first()).toBeVisible()
  await expect(page.getByRole('heading', { name: 'Buy' })).toBeVisible()
  await page.getByRole('button', { name: 'Ask AI for a call' }).click()

  await expect(page.getByRole('heading', { name: 'Sell', exact: true })).toBeVisible()
  await expect(page.getByRole('link', { name: 'Nokia wins an order' })).toBeVisible()
  await expect(page.getByText('The order lifts the outlook.')).toBeVisible()
  await expectNoSeriousViolations(page)
})

test('an agent token is created once and revoked', async ({ page }) => {
  await stubApi(page, {
    ...deskStubs,
    'POST /mcp/tokens': {
      status: 201,
      body: {
        id: 3,
        name: 'Laptop',
        scope: 'read',
        created_at: '2026-12-01T09:00:00Z',
        last_used_at: null,
        token: 'saffron-agent-secret',
      },
    },
    'DELETE /mcp/tokens/3': { status: 204 },
  })
  await page.goto('/ai')

  const agents = page.getByRole('region', { name: 'Connected agents' })
  await agents.getByLabel('Token name').fill('Laptop')
  await agents.getByRole('button', { name: 'Create a token' }).click()
  await expect(agents.getByText('saffron-agent-secret')).toBeVisible()

  await agents.getByRole('button', { name: 'Revoke the token Laptop' }).click()
  await agents.getByRole('button', { name: 'Confirm revoking the token Laptop' }).click()
  await expect(agents.getByText(/can no longer call Saffron/)).toBeVisible()

  await expectNoSeriousViolations(page)
})
