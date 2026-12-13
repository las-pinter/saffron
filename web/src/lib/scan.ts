/** World-event scans, as the API shows them. */

import { ApiError, api } from './api'

/** A holding a finding matches. */
export interface ScanMatch {
  instrument_id: number
  name: string
  percent: string
  confirmed: boolean
  /** Whether the holding has a written reason at all. */
  has_reason: boolean
  /** Whether that reason is marked broken now. */
  broken: boolean
}

/** One event of a scan. */
export interface ScanFinding {
  id: number
  headline: string
  detail: string
  regions: string[]
  sectors: string[]
  currencies: string[]
  severity: 'low' | 'medium' | 'high'
  matched: ScanMatch[]
}

/** A stored scan. */
export interface Scan {
  id: number
  asked_on: string
  asked_at: string
  model: string
  summary: string
  /** Whether this is the installation-day scan, so today's ask is spent. */
  scanned_today: boolean
  findings: ScanFinding[]
}

/** The portfolio's newest scan, or `null` when none was asked for. */
export async function readScan(portfolioId: number): Promise<Scan | null> {
  try {
    return await api.get<Scan>(`/portfolios/${portfolioId}/scan`)
  } catch (failure) {
    if (failure instanceof ApiError && failure.status === 404) return null
    throw failure
  }
}

/** Asks for a scan now. */
export function requestScan(portfolioId: number): Promise<Scan> {
  return api.post<Scan>(`/portfolios/${portfolioId}/scan`, {})
}

/** Confirms a finding for one holding, which marks its reason broken. */
export function confirmFinding(
  portfolioId: number,
  scan: Scan,
  finding: ScanFinding,
  instrumentId: number,
): Promise<Scan> {
  return api.post<Scan>(
    `/portfolios/${portfolioId}/scans/${scan.id}/findings/${finding.id}/confirm`,
    { instrument_id: instrumentId },
  )
}
