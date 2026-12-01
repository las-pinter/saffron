/** The news the API serves, with the AI reading when one exists. */

import { api } from './api'

export type Sentiment = 'negative' | 'neutral' | 'positive'

export interface NewsAnalysis {
  summary: string
  sentiment: Sentiment
  impact: number
  confidence: string
  model: string
  created_at: string
}

export interface NewsInstrument {
  id: number
  name: string
}

export interface NewsItem {
  id: number
  source: string
  source_id: string | null
  url: string
  title: string
  summary: string | null
  category: string | null
  publisher: string | null
  published_at: string
  instruments: NewsInstrument[]
  analysis: NewsAnalysis | null
}

/** The newest news of a portfolio's held instruments, or of one instrument. */
export function readNews(
  portfolioId: number,
  instrumentId?: number,
  limit = 20,
): Promise<NewsItem[]> {
  const scope = instrumentId === undefined ? '' : `&instrument_id=${instrumentId}`
  return api.get<NewsItem[]>(`/portfolios/${portfolioId}/news?limit=${limit}${scope}`)
}
