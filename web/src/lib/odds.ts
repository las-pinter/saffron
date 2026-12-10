/** Data odds, as the API serves them. */

import { api } from './api'
import type { Instrument, StandIn } from './book'

/** Where a horizon's figures came from. */
export type OddsSource = 'instrument' | 'stand_in' | 'none'

/** A share over a set of measured periods. */
export interface BeatShare {
  percent: string
  periods: number
}

/** One horizon's data odds. */
export interface HorizonOdds {
  years: number
  periods: number
  positive_percent: string
  beat: BeatShare | null
  fell_percent: string
  best_percent: string | null
  median_percent: string | null
  worst_percent: string | null
  source: OddsSource
  stand_in: StandIn | null
}

/** One instrument's data odds inside a portfolio. */
export interface OddsView {
  benchmark: string | null
  horizons: HorizonOdds[]
}

export function readOdds(portfolioId: number, instrumentId: number): Promise<OddsView> {
  return api.get<OddsView>(`/portfolios/${portfolioId}/instruments/${instrumentId}/odds`)
}

/** Chooses the stand-in, or returns it to the default with `null`. */
export function chooseStandIn(instrumentId: number, symbol: string | null): Promise<Instrument> {
  return api.put<Instrument>(`/instruments/${instrumentId}/stand-in`, { symbol })
}
