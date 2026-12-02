/** The newest read wins: an answer is dropped once a later read has started. */

import { useCallback, useMemo, useRef } from 'react'

export interface LatestRead {
  /** Claims the token of a read that is starting. */
  start: () => number
  /** Whether `token` still belongs to the newest read (a cleanup claims one too). */
  isLatest: (token: number) => boolean
}

/**
 * One token per read, so a slow answer cannot overwrite the one that replaced
 * it. Claim a token before the request and apply the answer only while it is
 * still the newest.
 */
export function useLatestRead(): LatestRead {
  const latest = useRef(0)
  const start = useCallback(() => {
    latest.current += 1
    return latest.current
  }, [])
  const isLatest = useCallback((token: number) => token === latest.current, [])
  return useMemo(() => ({ start, isLatest }), [start, isLatest])
}
