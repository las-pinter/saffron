/** The scheduled market refresh, run on demand from the overview. */

import { api } from './api'

/** What a refresh stored. */
export interface Refreshed {
  quotes: number
  history: number
  breakdowns: number
  fx: number
  failed: number
  /** The instruments that got no usable price. */
  failed_names: string[]
}

/** Asks the providers for every listing now, ignoring the scheduled windows. */
export function refreshPrices(): Promise<Refreshed> {
  return api.post<Refreshed>('/prices/refresh')
}
