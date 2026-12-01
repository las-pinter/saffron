/** The installation-wide investable universe, as the API serves it. */

import { api } from './api'

export interface UniverseItem {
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
}

export function readUniverse(): Promise<UniverseItem[]> {
  return api.get<UniverseItem[]>('/universe')
}

/** Adds an instrument an administrator chose; a known one keeps its stored fee. */
export function addToUniverse(
  instrumentId: number,
  feePercent: string | null,
): Promise<UniverseItem> {
  return api.post<UniverseItem>('/universe', {
    instrument_id: instrumentId,
    ...(feePercent === null ? {} : { fee_percent: feePercent }),
  })
}

/** Sets the TER, or clears it with `null`. */
export function setUniverseFee(
  instrumentId: number,
  feePercent: string | null,
): Promise<UniverseItem> {
  return api.patch<UniverseItem>(`/universe/${instrumentId}`, { fee_percent: feePercent })
}

export function removeFromUniverse(instrumentId: number): Promise<void> {
  return api.delete(`/universe/${instrumentId}`)
}
