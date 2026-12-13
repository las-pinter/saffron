/** Stress tests, as the API serves them. */

import { api } from './api'

/** A holding that replayed on a stand-in index. */
export interface StandInUse {
  name: string
  symbol: string
}

export interface Replay {
  key: string
  from: string
  to: string
  value: string
  change: string
  percent: string
  stand_ins: StandInUse[]
  unmeasured: string[]
}

export interface Stress {
  base_currency: string
  as_of: string
  replays: Replay[]
}

export interface Shock {
  kind: string
  key: string
  shock: string
  value: string
  exposed: string
  exposed_percent: string
  change: string
  percent: string
  /** Whether the exposure map holds that bucket at all. */
  known: boolean
}

/** The three replays of the portfolio. */
export function readStress(portfolioId: number): Promise<Stress> {
  return api.get<Stress>(`/portfolios/${portfolioId.toString()}/stress`)
}

/** What one hypothetical change to one bucket would cost. */
export function tryShock(
  portfolioId: number,
  kind: string,
  key: string,
  shock: string,
): Promise<Shock> {
  return api.post<Shock>(`/portfolios/${portfolioId.toString()}/stress/shock`, {
    kind,
    key,
    shock,
  })
}
