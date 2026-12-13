/** A holding's written reason, as the API serves it. */

import { api } from './api'

export interface Reason {
  instrument_id: number
  /** The text, or `null` when none was written. */
  reason: string | null
  /** The day it was marked broken, or `null` while it holds. */
  broken_at: string | null
  updated_at: string | null
}

/** The reason of one holding. */
export function readReason(portfolioId: number, instrumentId: number): Promise<Reason> {
  return api.get<Reason>(
    `/portfolios/${portfolioId.toString()}/instruments/${instrumentId.toString()}/reason`,
  )
}

/** Writes it, and its broken mark. */
export function saveReason(
  portfolioId: number,
  instrumentId: number,
  reason: string,
  broken: boolean,
): Promise<Reason> {
  return api.put<Reason>(
    `/portfolios/${portfolioId.toString()}/instruments/${instrumentId.toString()}/reason`,
    { reason, broken },
  )
}

/** Removes it. */
export function clearReason(portfolioId: number, instrumentId: number): Promise<void> {
  return api.delete(
    `/portfolios/${portfolioId.toString()}/instruments/${instrumentId.toString()}/reason`,
  )
}
