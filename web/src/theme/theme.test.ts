import { beforeEach, describe, expect, it, vi } from 'vitest'
import { THEME_KEY, applyTheme, clearTheme, currentTheme, storedTheme } from './theme'

beforeEach(() => {
  clearTheme()
  window.localStorage.clear()
  delete document.documentElement.dataset.theme
  document.head.innerHTML =
    '<meta name="color-scheme" content="dark"><meta name="theme-color" content="#1a0f0a">'
})

describe('theme', () => {
  it('defaults to saffron night', () => {
    expect(storedTheme()).toBe('dark')
  })

  it('reads a stored light choice', () => {
    window.localStorage.setItem(THEME_KEY, 'light')

    expect(storedTheme()).toBe('light')
  })

  it('treats an unknown stored value as the default', () => {
    window.localStorage.setItem(THEME_KEY, 'sepia')

    expect(storedTheme()).toBe('dark')
  })

  it('follows the theme the page already shows', () => {
    document.documentElement.dataset.theme = 'light'

    expect(currentTheme()).toBe('light')
  })

  it('applies a theme to the page, the browser chrome, and the choice', () => {
    applyTheme('light')

    expect(document.documentElement.dataset.theme).toBe('light')
    expect(document.querySelector('meta[name="color-scheme"]')).toHaveAttribute('content', 'light')
    expect(document.querySelector('meta[name="theme-color"]')).toHaveAttribute('content', '#f1e8da')
    expect(storedTheme()).toBe('light')
  })

  it('keeps both directions working when storage refuses writes', () => {
    const setItem = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('quota')
    })

    applyTheme('light')
    expect(currentTheme()).toBe('light')
    applyTheme('dark')
    expect(document.documentElement.dataset.theme).toBe('dark')
    expect(currentTheme()).toBe('dark')

    setItem.mockRestore()
  })
})
