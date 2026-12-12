/** The scheduled market refresh, run on demand from the overview. */

import { api } from './api'

/** What a refresh stored. */
export interface Refreshed {
  quotes: number
  history: number
  breakdowns: number
  fx: number
  failed: number
}

/** Asks the providers for every listing now, ignoring the scheduled windows. */
export function refreshPrices(): Promise<Refreshed> {
  return api.post<Refreshed>('/prices/refresh')
}
