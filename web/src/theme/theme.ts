/** The chosen theme, remembered per browser; saffron night stays the default. */

import { useSyncExternalStore } from 'react'

export type Theme = 'dark' | 'light'

export const THEME_KEY = 'saffron.theme'

const listeners = new Set<() => void>()

/** The theme in force once a choice is applied; the page owns it from then on. */
let current: Theme | null = null

/** The stored choice; anything but a stored "light" is the default, saffron night. */
export function storedTheme(): Theme {
  try {
    return window.localStorage.getItem(THEME_KEY) === 'light' ? 'light' : 'dark'
  } catch {
    // A browser that refuses storage has no choice to read.
    return 'dark'
  }
}

/** The theme the page shows: the pre-paint choice, then the stored one. */
export function currentTheme(): Theme {
  if (current === null) {
    const shown = document.documentElement.dataset.theme
    current = shown === 'light' || shown === 'dark' ? shown : storedTheme()
  }
  return current
}

/** Applies a theme to the page, its browser chrome, and the stored choice. */
export function applyTheme(theme: Theme) {
  current = theme
  document.documentElement.dataset.theme = theme
  document.querySelector('meta[name="color-scheme"]')?.setAttribute('content', theme)
  document
    .querySelector('meta[name="theme-color"]')
    ?.setAttribute('content', theme === 'light' ? '#f1e8da' : '#1a0f0a')
  try {
    window.localStorage.setItem(THEME_KEY, theme)
  } catch {
    // Storage can refuse the write; the choice still holds for this visit.
  }
  for (const listener of listeners) listener()
}

/** Forgets the in-memory choice; tests use it between cases. */
export function clearTheme() {
  current = null
}

function subscribe(listener: () => void) {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

/** The chosen theme, and a setter that applies and remembers it. */
export function useTheme(): { theme: Theme; setTheme: (theme: Theme) => void } {
  const theme = useSyncExternalStore(subscribe, currentTheme, (): Theme => 'dark')
  return { theme, setTheme: (next: Theme) => applyTheme(next) }
}
