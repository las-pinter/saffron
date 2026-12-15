/** The overview's data: the performance report, the positions, and the accounts. */

import { useCallback, useEffect, useRef, useState } from 'react'
import { api } from '@/lib/api'
import type { Account } from '@/lib/book'
import { useErrorMessage } from '@/lib/errors'
import { rangeQuery, type Performance, type Positions, type Range } from '@/lib/performance'

export interface OverviewData {
  performance: Performance | null
  positions: Positions | null
  accounts: Account[] | null
  error: string | null
  /** Bumped on every finished read, so a section can re-read with it. */
  version: number
  /** Re-reads the page; `nextRange` overrides the range from the last render. */
  reload: (nextRange?: Range) => Promise<boolean>
}

interface Read {
  performance: Performance
  positions: Positions
  accounts: Account[]
}

async function readOverview(portfolioId: number, range: Range): Promise<Read> {
  const base = `/portfolios/${portfolioId}`
  const [performance, positions, accounts] = await Promise.all([
    api.get<Performance>(`${base}/performance${rangeQuery(range)}`),
    api.get<Positions>(`${base}/positions`),
    api.get<Account[]>(`${base}/accounts`),
  ])
  return { performance, positions, accounts }
}

/** Everything the page shows, read for one portfolio; `reload` picks up a change. */
export function useOverview(portfolioId: number | null, range: Range): OverviewData {
  const messageOf = useErrorMessage()
  const [performance, setPerformance] = useState<Performance | null>(null)
  const [positions, setPositions] = useState<Positions | null>(null)
  const [accounts, setAccounts] = useState<Account[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [version, setVersion] = useState(0)
  // A read that started before a range change must not overwrite the newer one.
  const latest = useRef(0)

  const apply = useCallback((read: Read) => {
    setPerformance(read.performance)
    setPositions(read.positions)
    setAccounts(read.accounts)
    setError(null)
    setVersion((count) => count + 1)
  }, [])

  const reload = useCallback(
    (nextRange?: Range) => {
      if (portfolioId === null) return Promise.resolve(false)
      const generation = ++latest.current
      return readOverview(portfolioId, nextRange ?? range)
        .then((read) => {
          if (latest.current === generation) apply(read)
          return true
        })
        .catch((failure: unknown) => {
          if (latest.current === generation) setError(messageOf(failure))
          return false
        })
    },
    [portfolioId, range, apply, messageOf],
  )

  useEffect(() => {
    void reload()
  }, [reload])

  return { performance, positions, accounts, error, version, reload }
}
