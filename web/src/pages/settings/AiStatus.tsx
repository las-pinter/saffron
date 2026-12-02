import { useCallback, useEffect, useState, type ReactNode } from 'react'
import { api, type AiStatus } from '@/lib/api'
import { useLatestRead } from '@/lib/latestRead'
import { AiStatusContext } from './aiStatusContext'

/** One read of `/ai/status` for the whole settings page, shared by its sections. */
export function AiStatusProvider({ children }: { children: ReactNode }) {
  const [status, setStatus] = useState<AiStatus | null>(null)
  const [failed, setFailed] = useState(false)
  // A save may read the status before the page's own first read answers.
  const read = useLatestRead()

  useEffect(() => {
    let live = true
    const mine = read.start()
    api
      .get<AiStatus>('/ai/status')
      .then((value) => {
        if (!live || !read.isLatest(mine)) return
        setStatus(value)
        setFailed(false)
      })
      // A status the server cannot build leaves the form that repairs it on
      // screen; the sections say the read failed rather than loading forever.
      .catch(() => {
        if (live && read.isLatest(mine)) setFailed(true)
      })
    return () => {
      live = false
      read.start()
    }
  }, [read])

  // A saved endpoint or model changes what the status says; the sections that
  // make such a change ask for this read instead of patching their copy.
  const refresh = useCallback(async () => {
    const mine = read.start()
    try {
      const value = await api.get<AiStatus>('/ai/status')
      if (!read.isLatest(mine)) return
      setStatus(value)
      setFailed(false)
    } catch {
      if (read.isLatest(mine)) setFailed(true)
    }
  }, [read])

  return (
    <AiStatusContext.Provider value={{ status, setStatus, refresh, failed }}>
      {children}
    </AiStatusContext.Provider>
  )
}
