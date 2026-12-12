/** The portfolio's risk figures, as the API serves them. */

import { api } from './api'

export interface RiskFigure {
  key: string
  /** The measured value; `null` when the portfolio has nothing to measure. */
  value: string | null
  /** `percent` or `percentage_points`. */
  unit: string
  /** `green`, `amber`, or `red`. */
  level: string
  amber: string
  red: string
  /** Whether the lines are the portfolio's own rather than the defaults. */
  custom: boolean
}

export interface Risk {
  base_currency: string
  as_of: string
  figures: RiskFigure[]
}

/** The risk figures of the portfolio. */
export function readRisk(portfolioId: number): Promise<Risk> {
  return api.get<Risk>(`/portfolios/${portfolioId.toString()}/risk`)
}
