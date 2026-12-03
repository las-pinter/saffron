import { useCallback, useSyncExternalStore } from 'react'

/**
 * The portfolio's unread count, shared by the bell and the overview band, so an
 * alert marked read in one panel is gone from the other at once. A change is
 * announced on its own channel, and each panel re-reads the list it shows.
 */
const counts = new Map<number, number>()
const countListeners = new Map<number, Set<() => void>>()
const changeListeners = new Map<number, Set<() => void>>()

type Listeners = Map<number, Set<() => void>>

function notify(listeners: Listeners, portfolioId: number): void {
  for (const listener of listeners.get(portfolioId) ?? []) listener()
}

function subscribe(listeners: Listeners, portfolioId: number, listener: () => void): () => void {
  const set = listeners.get(portfolioId) ?? new Set()
  set.add(listener)
  listeners.set(portfolioId, set)
  return () => {
    set.delete(listener)
  }
}

/** Shares the count a panel has just read with every other panel. */
export function publishUnread(portfolioId: number, count: number): void {
  counts.set(portfolioId, count)
  notify(countListeners, portfolioId)
}

/** Tells the panels that an alert changed, so each re-reads what it shows. */
export function publishChange(portfolioId: number): void {
  notify(changeListeners, portfolioId)
}

/** Runs `listener` on every change; returns the unsubscribe. */
export function subscribeChange(portfolioId: number, listener: () => void): () => void {
  return subscribe(changeListeners, portfolioId, listener)
}

/** The portfolio's unread count as the newest read left it. */
export function useUnreadCount(portfolioId: number): number {
  const listen = useCallback(
    (listener: () => void) => subscribe(countListeners, portfolioId, listener),
    [portfolioId],
  )
  return useSyncExternalStore(listen, () => counts.get(portfolioId) ?? 0)
}

/** Forgets every count and listener, so a test starts from a clean page. */
export function clearUnread(): void {
  counts.clear()
  countListeners.clear()
  changeListeners.clear()
}
