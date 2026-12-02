import { createContext } from 'react'
import type { AiStatus } from '@/lib/api'

/** The settings page's one copy of `/ai/status`. */
export interface AiStatusValue {
  /** The installation's AI status, or null until it is read (or when it cannot be). */
  status: AiStatus | null
  /** Keeps the shared copy in step with a value a section already holds. */
  setStatus: (next: AiStatus) => void
  /** Re-reads the status after a change this page made, such as a saved endpoint. */
  refresh: () => Promise<void>
  /** Whether the read failed, so a section shows the failure rather than loading forever. */
  failed: boolean
}

export const AiStatusContext = createContext<AiStatusValue>({
  status: null,
  setStatus: () => {},
  refresh: async () => {},
  failed: false,
})
