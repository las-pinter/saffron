/** The weekly risk reviews of a portfolio, as the API serves them. */

import type { Grade } from './alerts'
import { api } from './api'

/** One risk figure now and in the earlier review. */
export interface ReviewFigure {
  key: string
  /** `percent` or `percentage_points`. */
  unit: string
  value: string | null
  level: string
  before_value: string | null
  /** `null` when there was no earlier review. */
  before_level: string | null
}

/** One exposure share now and in the earlier review. */
export interface ReviewShare {
  /** `asset_class`, `region`, `sector`, or `currency`. */
  dimension: string
  key: string
  percent: string
  /** `null` when the share was not there a week earlier. */
  before_percent: string | null
}

/** How many alerts of one kind and grade fired in the week. */
export interface ReviewAlertCount {
  kind: string
  grade: Grade
  count: number
}

export interface Review {
  /** The Sunday it was written on. */
  week: string
  facts: {
    as_of: string
    /** The week of the earlier review it compares with; `null` for the first. */
    since: string | null
    figures: ReviewFigure[]
    exposure: ReviewShare[]
    alerts: ReviewAlertCount[]
  }
  /** The AI note; `null` when no provider wrote one. */
  note: string | null
  model: string | null
  created_at: string
}

/** How far a share must move, in percentage points, to be named. */
export const MOVE_PP = 1

/** The shares that moved by at least {@link MOVE_PP} since the earlier review. */
export function movedShares(review: Review): ReviewShare[] {
  if (review.facts.since === null) return []
  return review.facts.exposure.filter(
    (share) => Math.abs(Number(share.percent) - Number(share.before_percent ?? '0')) >= MOVE_PP,
  )
}

/** How many figures of the review are red, and how many amber. */
export function levelCounts(review: Review): { red: number; amber: number } {
  const count = (level: string) =>
    review.facts.figures.filter((figure) => figure.level === level).length
  return { red: count('red'), amber: count('amber') }
}

/** How many alerts fired in the review's week. */
export function alertTotal(review: Review): number {
  return review.facts.alerts.reduce((sum, count) => sum + count.count, 0)
}

/** The portfolio's newest reviews, newest first. */
export function readReviews(portfolioId: number): Promise<Review[]> {
  return api.get<Review[]>(`/portfolios/${portfolioId.toString()}/reviews`)
}
