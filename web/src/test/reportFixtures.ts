/** A performance report and its positions, for the overview and holding tests. */

import type { Performance, Positions } from '@/lib/performance'
import type { Exposure } from '@/lib/exposure'
import type { OddsView } from '@/lib/odds'
import type { Reason } from '@/lib/reasons'
import type { Risk } from '@/lib/risk'
import type { Stress } from '@/lib/stress'
import type { Outlook } from '@/lib/outlook'
import type { SellCost } from '@/lib/sellCost'
import { todayIso } from '@/lib/format'
import { ACCOUNT, BUY, DIVIDEND, NOKIA, PORTFOLIO, STATE } from '@/test/bookFixtures'
import type { Routes } from '@/test/fakeApi'
import { LAS, signedIn } from '@/test/fixtures'

/** The overview's exposure map: one fund broken down and one not. */
export const EXPOSURE: Exposure = {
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

/** The holding page's written reason: one that still holds. */
export const REASON: Reason = {
  instrument_id: 3,
  reason: 'A cheap stake in the network business.',
  broken_at: null,
  updated_at: '2026-11-24T09:00:00Z',
}

/** The holding page's reason before anyone writes one. */
export const NO_REASON: Reason = {
  instrument_id: 3,
  reason: null,
  broken_at: null,
  updated_at: null,
}

/** What selling six units would cost: under the room, so nothing is taxed. */
export const SELL_COST: SellCost = {
  currency: 'EUR',
  day: todayIso(),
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

/** The overview's risk figures: one of each colour, one line of its own. */
export const RISK: Risk = {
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

/** The overview's stress tests: a replay on the book's own history, one on a
 * stand-in, and one naming a holding nothing could measure. */
export const STRESS: Stress = {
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

/** The holding page's data odds: the 5-year horizon rests on the stand-in. */
export const ODDS: OddsView = {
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

export const PERFORMANCE: Performance = {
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

export const POSITIONS: Positions = {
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

export const PRICES = [
  { date: '2026-01-05', close: '50', currency: 'EUR', source: 'test' },
  { date: '2026-06-01', close: '55', currency: 'EUR', source: 'test' },
  { date: '2026-11-25', close: '60', currency: 'EUR', source: 'test' },
]

const FEE = {
  id: 40,
  account_id: 11,
  instrument_id: null,
  kind: 'fee',
  date: '2026-11-22',
  quantity: null,
  price: null,
  amount: '2',
  fee: '0',
  currency: 'EUR',
  fx_rate: null,
  note: null,
}

/** The holding page's outlook: one passed year, the later horizons unscored. */
export const OUTLOOK: Outlook = {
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
    {
      years: 3,
      positive: 0.66,
      beats_benchmark: 0.5,
      falls_20: 0.3,
      score: null,
    },
    {
      years: 5,
      positive: 0.7,
      beats_benchmark: 0.52,
      falls_20: 0.4,
      score: null,
    },
  ],
}

/** The signed-in report: one portfolio, one holding, its price history. */
export function report(): Routes {
  return {
    'GET /auth/state': signedIn(LAS),
    'GET /portfolios': { body: [PORTFOLIO] },
    'GET /portfolios/7/performance': { body: PERFORMANCE },
    'GET /portfolios/7/formulas': { body: [] },
    'GET /portfolios/7/positions': { body: POSITIONS },
    'GET /portfolios/7/accounts': { body: [ACCOUNT] },
    'GET /portfolios/7/holdings': { body: [STATE] },
    'GET /portfolios/7/transactions': { body: [BUY, DIVIDEND, FEE] },
    'GET /instruments/3': { body: NOKIA },
    'GET /instruments/3/prices': { body: PRICES },
    'GET /portfolios/7/exposure': { body: EXPOSURE },
    'GET /portfolios/7/risk': { body: RISK },
    'GET /portfolios/7/stress': { body: STRESS },
    'GET /portfolios/7/instruments/3/odds': { body: ODDS },
    'GET /portfolios/7/instruments/3/outlook': { body: OUTLOOK },
    'GET /portfolios/7/instruments/3/reason': { body: REASON },
    'GET /portfolios/7/instruments/3/sell-cost': { body: SELL_COST },
  }
}
