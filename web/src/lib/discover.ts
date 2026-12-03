/** The discover page's data, as the API serves it. */

import { api } from './api'

export interface DiscoverCandidate {
  instrument_id: number
  name: string
  kind: string
  isin: string | null
  currency: string
  symbol: string | null
  asset_class: string
  region: string
  fee_percent: string | null
  return_6m: string | null
  drawdown: string | null
  as_of: string | null
  checked_at: string | null
  fit_percent: string | null
  watched: boolean
  note: string | null
}

export interface DiscoverShare {
  key: string
  value: string
  weight_percent: string
  target_percent: string | null
  drift_pp: string | null
}

export interface Discover {
  scanned_day: string | null
  allocation: DiscoverShare[]
  candidates: DiscoverCandidate[]
  reviewed_day: string | null
}

export function readDiscover(portfolioId: number): Promise<Discover> {
  return api.get<Discover>(`/portfolios/${portfolioId}/discover`)
}

/** What a manual scan stored. */
export interface Scanned {
  scanned: number
}

/** Runs the daily scan now instead of waiting for 08:00. */
export function scanNow(): Promise<Scanned> {
  return api.post<Scanned>('/discover/scan')
}

export function watchInstrument(portfolioId: number, instrumentId: number): Promise<void> {
  return api.post(`/portfolios/${portfolioId}/discover/watchlist`, {
    instrument_id: instrumentId,
  })
}

export function unwatchInstrument(portfolioId: number, instrumentId: number): Promise<void> {
  return api.delete(`/portfolios/${portfolioId}/discover/watchlist/${instrumentId}`)
}
