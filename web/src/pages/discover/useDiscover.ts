/** The discover page's data: the portfolio's ranked candidates and its review. */

import { useCallback, useEffect, useRef, useState } from 'react'
import { useErrorMessage } from '@/lib/errors'
import { readDiscover, type Discover } from '@/lib/discover'

export interface DiscoverData {
  discover: Discover | null
  error: string | null
  loaded: boolean
  /** Re-reads the page; resolves true when the answer was applied. */
  reload: () => Promise<boolean>
}

/** Everything the page shows, read for one portfolio; `reload` picks up a change. */
export function useDiscover(portfolioId: number | null): DiscoverData {
  const [discover, setDiscover] = useState<Discover | null>(null)
  const [error, setError] = useState<string | null>(null)
  const messageOf = useErrorMessage()
  // A read that started before a newer one finished must not overwrite it.
  const latest = useRef(0)
  const apply = useCallback((read: Discover) => {
    setDiscover(read)
    setError(null)
  }, [])
  const fail = useCallback(
    (failure: unknown) => {
      setError(messageOf(failure))
    },
    [messageOf],
  )

  useEffect(() => {
    if (portfolioId === null) return
    let live = true
    const generation = ++latest.current
    readDiscover(portfolioId)
      .then((read) => {
        if (live && latest.current === generation) apply(read)
      })
      .catch((failure: unknown) => {
        if (live && latest.current === generation) fail(failure)
      })
    return () => {
      live = false
    }
  }, [portfolioId, apply, fail])

  const reload = useCallback(() => {
    if (portfolioId === null) return Promise.resolve(false)
    const generation = ++latest.current
    return readDiscover(portfolioId)
      .then((read) => {
        if (latest.current === generation) apply(read)
        return true
      })
      .catch((failure: unknown) => {
        if (latest.current === generation) fail(failure)
        return false
      })
  }, [portfolioId, apply, fail])

  return {
    discover: portfolioId === null ? null : discover,
    error,
    loaded: portfolioId !== null && discover !== null,
    reload,
  }
}
