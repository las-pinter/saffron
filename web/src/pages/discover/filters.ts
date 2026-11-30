/** Which candidates a chip shows. */

import type { DiscoverCandidate } from '@/lib/discover'

export type Filter = 'all' | 'stocks' | 'etfs' | 'funds' | 'watchlist'

/** The chips, in their display order. */
export const FILTERS: Filter[] = ['all', 'stocks', 'etfs', 'funds', 'watchlist']

/** The candidates a chip shows. */
export function shownBy(candidates: DiscoverCandidate[], filter: Filter): DiscoverCandidate[] {
  switch (filter) {
    case 'stocks':
      return candidates.filter((candidate) => candidate.kind === 'stock')
    case 'etfs':
      return candidates.filter((candidate) => candidate.kind === 'etf')
    case 'funds':
      return candidates.filter((candidate) => candidate.kind === 'fund')
    case 'watchlist':
      return candidates.filter((candidate) => candidate.watched)
    default:
      return candidates
  }
}
