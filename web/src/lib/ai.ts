/** The AI desk's data, as the API serves it. */

import { api, type AiStatus } from './api'

export type Direction = 'buy' | 'hold' | 'sell'
export type Confidence = 'low' | 'medium' | 'high'

export interface Digest {
  day: string
  text: string
  model: string
  created_at: string
}

export interface CallScore {
  months: number
  instrument_percent: string
  benchmark_percent: string
  difference: string
  correct: boolean
  as_of: string
}

export interface AiCall {
  id: number
  instrument_id: number
  instrument_name: string
  direction: Direction
  confidence: Confidence
  reasons: string[]
  invalidation: string
  data_used: string[]
  price: string
  price_date: string
  currency: string
  benchmark_name: string
  called_at: string
  model: string
  scores: CallScore[]
}

export interface CalibrationBand {
  confidence: Confidence
  scored: number
  correct: number
  hit_percent: string | null
}

export interface TrackRecord {
  calls: AiCall[]
  calibration: CalibrationBand[]
}

export interface AskAnswer {
  answer: string
  tools: string[]
  /** The pages the provider's web search used. */
  sources: string[]
}

/** The newest digest, when one was written. */
export function readDigest(portfolioId: number): Promise<Digest | null> {
  return api.get<Digest | null>(`/portfolios/${portfolioId}/digest`)
}

/** The newest digests, newest first. */
export function readDigestHistory(portfolioId: number): Promise<Digest[]> {
  return api.get<Digest[]>(`/portfolios/${portfolioId}/digest/history`)
}

/** Every call with its scores and the calibration. */
export function readTrackRecord(portfolioId: number): Promise<TrackRecord> {
  return api.get<TrackRecord>(`/portfolios/${portfolioId}/calls`)
}

/** Writes today's digest now, replacing an earlier one. */
export function runDigest(portfolioId: number): Promise<Digest> {
  return api.post<Digest>(`/portfolios/${portfolioId}/digest/run`)
}

/** Asks one question about one portfolio. */
export function ask(portfolioId: number, question: string, search: boolean): Promise<AskAnswer> {
  return api.post<AskAnswer>(`/portfolios/${portfolioId}/ask`, { question, search })
}

/** Turns the caller's own web search switch on or off. */
export function setWebSearch(enabled: boolean): Promise<{ enabled: boolean }> {
  return api.patch('/ai/web_search', { enabled })
}

/** Spends one AI request on a call for the instrument. */
export function makeCall(portfolioId: number, instrumentId: number): Promise<AiCall> {
  return api.post<AiCall>(`/portfolios/${portfolioId}/instruments/${instrumentId}/call`)
}

/** This month's spend and the caller's privacy mode. */
export function readStatus(): Promise<AiStatus> {
  return api.get<AiStatus>('/ai/status')
}

/** The bar width a confidence band stands for, in percent. */
export function confidenceWidth(confidence: Confidence): number {
  switch (confidence) {
    case 'high':
      return 100
    case 'medium':
      return 66
    default:
      return 33
  }
}

/** The newest score of a call, when any horizon has passed. */
export function newestScore(call: AiCall): CallScore | null {
  return call.scores.reduce<CallScore | null>(
    (newest, score) => (newest === null || score.months > newest.months ? score : newest),
    null,
  )
}
