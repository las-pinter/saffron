/** A performance report and its positions, for the overview and holding tests. */

import type { Performance, Positions } from '@/lib/performance'
import { ACCOUNT, BUY, DIVIDEND, NOKIA, PORTFOLIO, STATE } from '@/test/bookFixtures'
import type { Routes } from '@/test/fakeApi'
import { LAS, signedIn } from '@/test/fixtures'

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
  }
}
