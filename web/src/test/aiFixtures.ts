/** The AI desk's API, as the tests read it: a digest, two calls, and the spend. */

import type { AiStatus, SettingsView } from '@/lib/api'
import type { AiCall, CalibrationBand, Digest } from '@/lib/ai'
import type { Routes } from '@/test/fakeApi'

export const DESK_ANSWER = 'You hold 600 EUR of Nokia.'

export const DIGEST: Digest = {
  day: '2026-11-25',
  text: 'A calm morning for the book.\nNokia carried the day.',
  model: 'gpt-4.1',
  created_at: '2026-11-25T05:00:00Z',
}

export const EARLIER: Digest = {
  day: '2026-11-24',
  text: 'Quiet, with one alert.',
  model: 'gpt-4.1',
  created_at: '2026-11-24T05:00:00Z',
}

export const HELD_CALL: AiCall = {
  id: 1,
  instrument_id: 3,
  instrument_name: 'Nokia',
  direction: 'buy',
  confidence: 'high',
  reasons: ['The order book is full.', 'The price is near the cost.'],
  invalidation: 'A close below the average cost.',
  data_used: ['Prices to yesterday.'],
  price: '60',
  price_date: '2026-11-25',
  currency: 'EUR',
  benchmark_name: 'iShares Core MSCI World',
  called_at: '2026-11-24T10:00:00Z',
  model: 'gpt-4.1',
  scores: [
    {
      months: 1,
      instrument_percent: '5',
      benchmark_percent: '1',
      difference: '4',
      correct: true,
      as_of: '2026-11-25',
    },
  ],
}

export const IDEA_CALL: AiCall = {
  ...HELD_CALL,
  id: 2,
  instrument_id: 9,
  instrument_name: 'OP-Eurooppa Indeksi B',
  direction: 'hold',
  confidence: 'low',
  called_at: '2026-11-25T09:00:00Z',
  scores: [],
}

export const CALIBRATION: CalibrationBand[] = [
  { confidence: 'high', scored: 2, correct: 2, hit_percent: '100' },
  { confidence: 'medium', scored: 4, correct: 2, hit_percent: '50' },
  { confidence: 'low', scored: 0, correct: 0, hit_percent: null },
]

/** A settings view with the AI part a test names. */
export function aiView(overrides: Partial<SettingsView['ai']> = {}): SettingsView['ai'] {
  return {
    provider: 'anthropic',
    anthropic_base: 'https://api.anthropic.com',
    anthropic_model: 'claude-sonnet-5-5',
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
    ...overrides,
  }
}

/** A settings view around `ai`. */
export function settingsView(ai: Partial<SettingsView['ai']> = {}): SettingsView {
  return {
    ft_fallback: false,
    op_funds: true,
    digest_on: false,
    discovery_on: false,
    review_on: false,
    ntfy: { url: '', topic: '', token_set: false, ready: false },
    news: { nasdaq: true, google: true },
    ai: aiView(ai),
  }
}

/** An AI status with the fields a test names. */
export function aiStatus(overrides: Partial<AiStatus> = {}): AiStatus {
  return {
    configured: true,
    provider: 'anthropic',
    model: 'claude-sonnet-5-5',
    cap_eur: '10',
    spent_eur: '0',
    privacy: false,
    web_search: false,
    web_search_available: true,
    endpoint_error: null,
    ...overrides,
  }
}

export const STATUS: AiStatus = {
  configured: true,
  provider: 'openai',
  model: 'gpt-4.1',
  cap_eur: '10',
  spent_eur: '3.4',
  privacy: false,
  web_search: false,
  web_search_available: true,
  endpoint_error: null,
}

export const POSITIONS = {
  base_currency: 'EUR',
  as_of: '2026-11-25',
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

/** The desk's routes with a working ask handler that echoes one answer. */
export function desk(answer = DESK_ANSWER, status: Partial<AiStatus> = {}): Routes {
  return {
    'GET /mcp/tokens': { body: [] },
    'GET /auth/state': {
      body: {
        setup_required: false,
        user: {
          id: 1,
          username: 'las',
          display_name: 'Laszlo',
          is_admin: true,
          disabled: false,
          totp_enabled: false,
        },
      },
    },
    'GET /portfolios': {
      body: [
        {
          id: 7,
          name: 'Household',
          base_currency: 'EUR',
          benchmark_instrument_id: null,
          role: 'owner',
          owner: { id: 1, username: 'las', display_name: 'Laszlo' },
          created_at: '2026-11-20T09:00:00Z',
          archived_at: null,
        },
      ],
    },
    'GET /portfolios/7/digest': { body: DIGEST },
    'GET /portfolios/7/digest/history': { body: [DIGEST, EARLIER] },
    'GET /portfolios/7/calls': {
      body: { calls: [HELD_CALL, IDEA_CALL], calibration: CALIBRATION },
    },
    'GET /portfolios/7/positions': { body: POSITIONS },
    'GET /ai/status': { body: { ...STATUS, ...status } },
    'POST /portfolios/7/ask': {
      body: { answer, tools: ['portfolio_summary'], sources: [] },
    },
  }
}
