import { expect, type Page } from '@playwright/test'
import { AxeBuilder } from '@axe-core/playwright'
import type { UserView } from '../src/lib/api'

export const LAS: UserView = {
  id: 1,
  username: 'las',
  display_name: 'Laszlo',
  is_admin: true,
  disabled: false,
  totp_enabled: false,
}

const BOB: UserView = {
  id: 2,
  username: 'bob',
  display_name: 'Bob',
  is_admin: false,
  disabled: false,
  totp_enabled: true,
}

interface Reply {
  status?: number
  body?: unknown
}

/** A fixed answer, or a function called on the request so a spec can change state. */
type Stub = Reply | (() => Reply)

/**
 * Answers every `/api` request by "METHOD /path" or by path alone; an unlisted path is
 * a 404.
 */
export async function stubApi(page: Page, stubs: Record<string, Stub>) {
  await page.route('**/api/**', async (route) => {
    const path = new URL(route.request().url()).pathname.replace(/^\/api/, '')
    const method = route.request().method().toUpperCase()
    const stub = stubs[`${method} ${path}`] ?? stubs[path]
    const reply = typeof stub === 'function' ? stub() : stub
    await route.fulfill(
      reply
        ? { status: reply.status ?? 200, json: reply.body ?? null }
        : { status: 404, json: { error: 'not_found', message: 'no stub' } },
    )
  })
}

/** The API a signed-in administrator sees, with no passkeys and no portfolios yet. */
export function signedIn(overrides: Partial<UserView> = {}): Record<string, Stub> {
  const user = { ...LAS, ...overrides }
  return {
    '/auth/state': { body: { setup_required: false, user } },
    '/auth/logout': { status: 204 },
    '/mcp/tokens': { body: [] },
    '/auth/passkeys': { body: [] },
    '/users': { body: [user, BOB] },
    '/settings': {
      body: {
        ft_fallback: false,
        digest_on: false,
        discovery_on: false,
        review_on: false,
        ntfy: { url: '', topic: '', token_set: false, ready: false },
        news: { nasdaq: true, google: true },
        ai: {
          provider: 'anthropic',
          anthropic_model: 'claude-sonnet-5-5',
          anthropic_base: 'https://api.anthropic.com',
          anthropic_key_set: false,
          openai_base: 'https://api.openai.com/v1',
          openai_model: '',
          openai_key_set: false,
          opencode_base: 'https://opencode.ai/inference/go/openai/v1',
          opencode_model: '',
          opencode_key_set: false,
          exa_key_set: false,
          exa_base: 'https://api.exa.ai',
          scheduled_search: false,
          search_price_eur: '0.005',
          search_price_default: '0.005',
          search_price_max: '1',
          cap_eur: '10',
          prices: '',
          reply_budget_digest: '',
          reply_budget_call: '',
          reply_budget_news: '',
          reply_budget_ask: '',
          reply_budget_discovery: '',
          reply_budget_formula: '',
          reply_budget_outlook: '',
          reply_budget_scan: '',
          reply_budget_review: '',
          reply_budget_defaults: {
            digest: 2000,
            call: 1200,
            news: 1000,
            ask: 2000,
            discovery: 2000,
            formula: 800,
            outlook: 1500,
            scan: 2000,
            review: 800,
          },
          reply_budget_max: 8000,
        },
      },
    },
    '/ai/status': {
      body: {
        configured: true,
        provider: 'anthropic',
        model: 'claude-sonnet-5-5',
        cap_eur: '10',
        spent_eur: '0',
        privacy: false,
        web_search: false,
        web_search_available: true,
        endpoint_error: null,
      },
    },
    '/portfolios': { body: [] },
  }
}

/** Fails on any axe violation of serious or critical impact. */
export async function expectNoSeriousViolations(page: Page) {
  const results = await new AxeBuilder({ page }).analyze()
  const serious = results.violations.filter(
    (violation) => violation.impact === 'serious' || violation.impact === 'critical',
  )
  expect(
    serious.map((violation) => `${violation.id}: ${violation.help}`),
    'axe violations of serious or critical impact',
  ).toEqual([])
}

/** The page never scrolls sideways. */
export async function expectNoHorizontalScroll(page: Page) {
  const overflow = await page.evaluate(
    () => document.documentElement.scrollWidth - window.innerWidth,
  )
  expect(overflow, 'pixels of horizontal overflow').toBeLessThanOrEqual(0)
}

/** An empty exposure map, for specs that visit the overview but do not read it. */
export const EMPTY_EXPOSURE = {
  base_currency: 'EUR',
  total: '0',
  asset_classes: [],
  regions: [],
  sectors: [],
  currencies: [],
  companies: [],
  not_broken_down: [],
  unpriced_currencies: [],
}

/** The overview's risk figures: one of each colour, one line of its own. */
export const RISK = {
  base_currency: 'EUR',
  as_of: '2026-11-25',
  figures: [
    {
      key: 'largest_holding',
      value: '50',
      unit: 'percent',
      level: 'red',
      amber: '20',
      red: '30',
      custom: false,
    },
    {
      key: 'largest_region',
      value: '60',
      unit: 'percent',
      level: 'green',
      amber: '70',
      red: '85',
      custom: false,
    },
    {
      key: 'largest_sector',
      value: '40',
      unit: 'percent',
      level: 'amber',
      amber: '30',
      red: '45',
      custom: false,
    },
    {
      key: 'outside_base_currency',
      value: '60',
      unit: 'percent',
      level: 'amber',
      amber: '60',
      red: '80',
      custom: false,
    },
    {
      key: 'equity_above_target',
      value: '3',
      unit: 'percentage_points',
      level: 'green',
      amber: '5',
      red: '10',
      custom: false,
    },
    {
      key: 'volatility',
      value: '21.5',
      unit: 'percent',
      level: 'amber',
      amber: '18',
      red: '25',
      custom: false,
    },
    {
      key: 'drawdown',
      value: '12',
      unit: 'percent',
      level: 'amber',
      amber: '10',
      red: '20',
      custom: true,
    },
  ],
}

/** No risk figures at all, for specs that visit the overview but do not read them. */
export const NO_RISK = {
  base_currency: 'EUR',
  as_of: '2026-11-25',
  figures: [],
}

/** The overview's stress tests: one replay of each kind. */
export const STRESS = {
  base_currency: 'EUR',
  as_of: '2026-11-25',
  replays: [
    {
      key: 'gfc_2008',
      from: '2008-01-01',
      to: '2008-12-31',
      value: '2000',
      change: '-700',
      percent: '-35',
      stand_ins: [],
      unmeasured: [],
    },
    {
      key: 'covid_2020',
      from: '2020-02-19',
      to: '2020-03-23',
      value: '2000',
      change: '-400',
      percent: '-20',
      stand_ins: [{ name: 'Nokia', symbol: '^GSPC' }],
      unmeasured: [],
    },
    {
      key: 'rates_2022',
      from: '2022-01-01',
      to: '2022-12-31',
      value: '2000',
      change: '-150',
      percent: '-7.5',
      stand_ins: [],
      unmeasured: ['Deep Fund'],
    },
  ],
}

/** No stress replays, for specs that visit the overview but do not read them. */
export const NO_STRESS = {
  base_currency: 'EUR',
  as_of: '2026-11-25',
  replays: [],
}

/** One stored world-event scan, with a tagged event that names a holding. */
export const SCAN = {
  id: 11,
  asked_on: '2026-11-25',
  asked_at: '2026-11-25T09:00:00Z',
  model: 'mock-model',
  summary: 'Trade friction between two large economies.',
  scanned_today: false,
  findings: [
    {
      id: 21,
      headline: 'New tariffs on machinery',
      detail: 'Two governments raised tariffs on the other\u2019s machinery imports.',
      regions: ['europe'],
      sectors: ['industrials'],
      currencies: ['eur'],
      severity: 'high',
      matched: [
        {
          instrument_id: 3,
          name: 'Nokia',
          percent: '40',
          confirmed: false,
          has_reason: true,
          broken: false,
        },
      ],
    },
  ],
}

/** A holding with no written reason. */
export const NO_REASON = {
  instrument_id: 3,
  reason: null,
  broken_at: null,
  updated_at: null,
}

/** What selling six units would cost: under the room, so nothing is taxed. */
export const SELL_COST = {
  currency: 'EUR',
  day: '2026-11-25',
  quantity: '6',
  price: '100',
  fee: '1',
  gross: '600',
  actual_cost: '300',
  deemed_cost: '120',
  gain: '299',
  rule: 'actual',
  tax: '0',
  room_before: '1000',
  room_after: '400',
  excluded: true,
  lots: [{ acquired: '2025-01-10', quantity: '6', unit_cost: '50' }],
}

/** Data odds with no measured history in any horizon, for pages that only show
 * the section. */
export const NO_ODDS = {
  benchmark: null,
  horizons: [1, 3, 5].map((years) => ({
    years,
    periods: 0,
    positive_percent: '0',
    beat: null,
    fell_percent: '0',
    best_percent: null,
    median_percent: null,
    worst_percent: null,
    source: 'none',
    stand_in: null,
  })),
}
