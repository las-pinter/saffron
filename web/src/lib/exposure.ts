/** The exposure map, as the API serves it. */

import { api } from './api'

export interface Bucket {
  key: string
  percent: string
}

export interface Company {
  name: string
  percent: string
}

export interface NotBrokenDown {
  instrument_id: number
  name: string
  percent: string
}

export interface Exposure {
  base_currency: string
  total: string
  asset_classes: Bucket[]
  regions: Bucket[]
  sectors: Bucket[]
  currencies: Bucket[]
  companies: Company[]
  not_broken_down: NotBrokenDown[]
  unpriced_currencies: string[]
}

/** The exposure map of the portfolio. */
export function readExposure(portfolioId: number): Promise<Exposure> {
  return api.get<Exposure>(`/portfolios/${portfolioId.toString()}/exposure`)
}
