import { useEffect, useState, type ReactNode } from 'react'
import { api, type AiStatus } from '@/lib/api'
import { AiStatusContext } from './aiStatusContext'

/** One read of `/ai/status` for the whole settings page, shared by its sections. */
export function AiStatusProvider({ children }: { children: ReactNode }) {
  const [status, setStatus] = useState<AiStatus | null>(null)
  const [failed, setFailed] = useState(false)

  useEffect(() => {
    let live = true
    api
      .get<AiStatus>('/ai/status')
      .then((value) => {
        if (live) setStatus(value)
      })
      // A status the server cannot build leaves the form that repairs it on
      // screen; the sections say the read failed rather than loading forever.
      .catch(() => {
        if (live) setFailed(true)
      })
    return () => {
      live = false
    }
  }, [])

  return (
    <AiStatusContext.Provider value={{ status, setStatus, failed }}>
      {children}
    </AiStatusContext.Provider>
  )
}
