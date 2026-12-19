/** Adding the ISIN of a fund that was stored without one. */

import { api } from './api'
import type { Instrument } from './book'

/** The fund a provider lists under an ISIN. */
export interface IsinMatch {
  isin: string
  name: string
  provider: string
}

/** Names the fund listed under `isin`; stores nothing. */
export function checkFundIsin(instrumentId: number, isin: string): Promise<IsinMatch> {
  return api.get<IsinMatch>(`/instruments/${instrumentId}/isin?isin=${encodeURIComponent(isin)}`)
}

export function saveFundIsin(instrumentId: number, isin: string): Promise<Instrument> {
  return api.put<Instrument>(`/instruments/${instrumentId}/isin`, { isin })
}
