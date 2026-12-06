/** The performance and position reports, as the API serves them. */

import type { LatestPrice } from './book'
import { todayIso } from './format'

export interface PerformancePoint {
  date: string
  value: string
  flow: string
}

export interface BenchmarkPoint {
  date: string
  value: string
}

export interface Benchmark {
  instrument_id: number
  points: BenchmarkPoint[]
}

export interface Share {
  key: string
  value: string
  weight_percent: string
  target_percent: string | null
  drift_pp: string | null
}

export interface Performance {
  from: string
  to: string
  base_currency: string
  points: PerformancePoint[]
  twr_percent: string | null
  xirr_percent: string | null
  day_change_value: string | null
  day_change_percent: string | null
  benchmark_percent: string | null
  benchmark: Benchmark | null
  allocation: { asset_class: Share[]; region: Share[] }
  unpriced_instruments: number[]
  unpriced_currencies: string[]
}

export interface Position {
  account_id: number
  instrument_id: number
  instrument_name: string
  instrument_currency: string
  quantity: string
  value: string
  weight_percent: string
  day_change_value: string | null
  day_change_percent: string | null
  cost_basis: string
  average_cost: string | null
  unrealised: string | null
  account_currency: string
  average_cost_instrument: string | null
  latest_price: LatestPrice | null
}

export interface Positions {
  base_currency: string
  as_of: string
  total: string
  /** Account cash at the close in the base currency, when every rate exists. */
  cash_value?: string | null
  positions: Position[]
  unpriced_instruments: number[]
  unpriced_currencies: string[]
}

export const RANGES = ['1M', '3M', 'YTD', '1Y', 'All'] as const

export type Range = (typeof RANGES)[number]

/** `date` shifted by whole months, its day clamped to the target month's length. */
function shiftMonths(date: Date, months: number): Date {
  const year = date.getUTCFullYear()
  const month = date.getUTCMonth() + months
  const last = new Date(Date.UTC(year, month + 1, 0)).getUTCDate()
  return new Date(Date.UTC(year, month, Math.min(date.getUTCDate(), last)))
}

/** The `from`/`to` a range asks for; `All` leaves both off. */
export function rangeDates(range: Range, today = todayIso()): { from?: string; to?: string } {
  if (range === 'All') return {}
  if (range === 'YTD') return { from: `${today.slice(0, 4)}-01-01`, to: today }
  const date = new Date(`${today}T00:00:00Z`)
  if (range === '1M') return { from: shiftMonths(date, -1).toISOString().slice(0, 10), to: today }
  if (range === '3M') return { from: shiftMonths(date, -3).toISOString().slice(0, 10), to: today }
  return { from: shiftMonths(date, -12).toISOString().slice(0, 10), to: today }
}

/** The query string a range adds to a request, empty for `All`. */
export function rangeQuery(range: Range): string {
  const { from, to } = rangeDates(range)
  const query = new URLSearchParams()
  if (from) query.set('from', from)
  if (to) query.set('to', to)
  const text = query.toString()
  return text === '' ? '' : `?${text}`
}

/** The difference of two decimal texts in percentage points. */
export function percentagePointGap(twr: string | null, benchmark: string | null): string | null {
  if (twr === null || benchmark === null) return null
  const value = Number(twr) - Number(benchmark)
  return Number.isFinite(value) ? String(value) : null
}
