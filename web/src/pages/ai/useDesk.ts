/** The AI desk's data: the digest, its history, the track record, and the spend. */

import { useCallback, useEffect, useRef, useState } from 'react'
import { api } from '@/lib/api'
import {
  readDigest,
  readDigestHistory,
  readStatus,
  readTrackRecord,
  type Digest,
  type TrackRecord,
} from '@/lib/ai'
import type { AiStatus } from '@/lib/api'
import type { Positions } from '@/lib/performance'

export interface DeskData {
  digest: Digest | null
  history: Digest[]
  track: TrackRecord | null
  status: AiStatus | null
  /** The instruments the portfolio holds now, for the calls filters. */
  held: Set<number>
  error: string | null
  loaded: boolean
  reload: () => void
}

interface Read {
  digest: Digest | null
  history: Digest[]
  track: TrackRecord
  status: AiStatus
  positions: Positions
}

async function readDesk(id: number): Promise<Read> {
  const [digest, history, track, status, positions] = await Promise.all([
    readDigest(id),
    readDigestHistory(id),
    readTrackRecord(id),
    readStatus(),
    api.get<Positions>(`/portfolios/${id}/positions`),
  ])
  return { digest, history, track, status, positions }
}

/** Everything the desk shows, read together; `reload` picks up a new digest. */
export function useDesk(portfolioId: number | null): DeskData {
  const [data, setData] = useState<Read | null>(null)
  const [error, setError] = useState<string | null>(null)
  // A read that started before a newer one finished must not overwrite it.
  const latest = useRef(0)
  const apply = useCallback((read: Read) => {
    setData(read)
    setError(null)
  }, [])
  const fail = useCallback((failure: unknown) => {
    setError(failure instanceof Error ? failure.message : String(failure))
  }, [])

  useEffect(() => {
    if (portfolioId === null) return
    let live = true
    const generation = ++latest.current
    readDesk(portfolioId)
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
    if (portfolioId === null) return
    const generation = ++latest.current
    readDesk(portfolioId)
      .then((read) => {
        if (latest.current === generation) apply(read)
      })
      .catch((failure: unknown) => {
        if (latest.current === generation) fail(failure)
      })
  }, [portfolioId, apply, fail])

  if (portfolioId === null) {
    return {
      digest: null,
      history: [],
      track: null,
      status: null,
      held: new Set(),
      error: null,
      loaded: false,
      reload,
    }
  }
  return {
    digest: data?.digest ?? null,
    history: data?.history ?? [],
    track: data?.track ?? null,
    status: data?.status ?? null,
    held: new Set((data?.positions.positions ?? []).map((position) => position.instrument_id)),
    error,
    loaded: data !== null,
    reload,
  }
}
