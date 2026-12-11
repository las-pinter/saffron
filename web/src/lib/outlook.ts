/** AI outlooks, as the API serves them. */

import { api, ApiError } from './api'

/** A forecast's Brier numbers for the three events; lower is better. */
export interface Brier {
  positive: number
  beats_benchmark: number
  falls_20: number
}

/** A passed horizon, scored against what happened. */
export interface HorizonScore {
  as_of: string
  instrument_percent: string
  benchmark_percent: string
  ai: Brier
  data: Brier | null
}

/** One horizon's event probabilities and its score once it passed. */
export interface HorizonOutlook {
  years: number
  positive: number
  beats_benchmark: number
  falls_20: number
  score: HorizonScore | null
}

/** One stored outlook. */
export interface Outlook {
  id: number
  instrument_id: number
  instrument_name: string
  risks: string[]
  bull: string
  base: string
  bear: string
  price: string
  price_date: string
  currency: string
  benchmark_name: string
  stand_in_symbol: string | null
  asked_at: string
  asked_on: string
  model: string
  horizons: HorizonOutlook[]
}

/** The instrument's newest outlook, or `null` when none was asked for yet. */
export async function readOutlook(
  portfolioId: number,
  instrumentId: number,
): Promise<Outlook | null> {
  try {
    return await api.get<Outlook>(`/portfolios/${portfolioId}/instruments/${instrumentId}/outlook`)
  } catch (failure) {
    if (failure instanceof ApiError && failure.status === 404) return null
    throw failure
  }
}

/** Asks the model for an outlook now. */
export function requestOutlook(portfolioId: number, instrumentId: number): Promise<Outlook> {
  return api.post<Outlook>(`/portfolios/${portfolioId}/instruments/${instrumentId}/outlook`)
}
