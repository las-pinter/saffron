import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { fakeApi } from '@/test/fakeApi'
import { LAS, signedIn } from '@/test/fixtures'
import { aiView } from '@/test/aiFixtures'
import { renderApp } from '@/test/renderApp'
import { clearTheme } from '@/theme/theme'
import { aiStatus } from '@/test/aiFixtures'

afterEach(() => {
  vi.unstubAllGlobals()
  clearTheme()
  window.localStorage.clear()
  delete document.documentElement.dataset.theme
})

async function mainNavigation() {
  return within(await screen.findByRole('navigation', { name: 'Main' }))
}

describe('Layout', () => {
  it('marks the overview link as current on the root path', async () => {
    fakeApi({ 'GET /auth/state': signedIn(LAS) })
    renderApp('/')

    expect((await mainNavigation()).getByRole('link', { name: 'Overview' })).toHaveAttribute(
      'aria-current',
      'page',
    )
  })

  it('moves the current marker when a navigation link is clicked', async () => {
    fakeApi({ 'GET /auth/state': signedIn(LAS) })
    const router = renderApp('/')

    await userEvent.click((await mainNavigation()).getByRole('link', { name: 'Holdings' }))

    expect(router.state.location.pathname).toBe('/holdings')
    expect(
      within(screen.getByRole('navigation', { name: 'Main' })).getByRole('link', {
        name: 'Holdings',
      }),
    ).toHaveAttribute('aria-current', 'page')
  })

  it('offers the same sections as tabs for a phone', async () => {
    fakeApi({ 'GET /auth/state': signedIn(LAS) })
    const router = renderApp('/')

    const tabs = within(await screen.findByRole('navigation', { name: 'Sections' }))
    expect(tabs.getAllByRole('link')).toHaveLength(5)
    await userEvent.click(tabs.getByRole('link', { name: 'AI desk' }))

    expect(router.state.location.pathname).toBe('/ai')
  })

  it('offers a skip link to the main content', async () => {
    fakeApi({ 'GET /auth/state': signedIn(LAS) })
    renderApp('/')

    const skip = await screen.findByRole('link', { name: 'Skip to content' })
    expect(skip).toHaveAttribute('href', '#main')
    expect(document.querySelector('main')).toHaveAttribute('id', 'main')
  })

  it('renders translated text instead of raw keys', async () => {
    fakeApi({ 'GET /auth/state': signedIn(LAS), 'GET /portfolios': { body: [] } })
    renderApp('/')

    expect(await screen.findByRole('heading', { name: 'Overview' })).toBeInTheDocument()
  })

  it('names the signed-in user in the account menu', async () => {
    fakeApi({ 'GET /auth/state': signedIn(LAS) })
    renderApp('/')

    await userEvent.click(await screen.findByText('Laszlo'))

    expect(screen.getByRole('link', { name: 'Settings' })).toHaveAttribute('href', '/settings')
  })

  it('toggles the light theme from the account menu', async () => {
    fakeApi({ 'GET /auth/state': signedIn(LAS) })
    renderApp('/')

    await userEvent.click(await screen.findByText('Laszlo'))
    const toggle = screen.getByRole('switch', { name: 'Light theme' })
    expect(toggle).toHaveAttribute('aria-checked', 'false')
    expect(toggle).toHaveTextContent('Off')

    await userEvent.click(toggle)

    expect(toggle).toHaveAttribute('aria-checked', 'true')
    expect(toggle).toHaveTextContent('On')
    expect(document.documentElement.dataset.theme).toBe('light')
    expect(window.localStorage.getItem('saffron.theme')).toBe('light')

    // A second click returns to the default, saffron night.
    await userEvent.click(toggle)

    expect(toggle).toHaveAttribute('aria-checked', 'false')
    expect(document.documentElement.dataset.theme).toBe('dark')
  })

  it('sends a signed-out visitor to the sign-in screen', async () => {
    fakeApi({ 'GET /auth/state': signedIn(null) })
    renderApp('/')

    expect(await screen.findByRole('heading', { name: 'Sign in' })).toBeInTheDocument()
  })

  it('returns to sign-in when a call reports the session is gone', async () => {
    fakeApi({
      'GET /auth/state': signedIn(LAS),
      'GET /auth/passkeys': { status: 401, body: { error: 'unauthenticated' } },
      'GET /users': { body: [LAS] },
      'GET /ai/status': { body: aiStatus() },
      'GET /settings': {
        body: {
          ft_fallback: false,
          digest_on: false,
          discovery_on: false,
          news: { nasdaq: true, google: true },
          ai: aiView(),
          ntfy: { url: '', topic: '', token_set: false, ready: false },
        },
      },
    })
    renderApp('/settings')

    expect(await screen.findByRole('heading', { name: 'Sign in' })).toBeInTheDocument()
  })

  it('ends the session and returns to sign-in when Sign out is clicked', async () => {
    const calls = fakeApi({
      'GET /auth/state': signedIn(LAS),
      'POST /auth/logout': { status: 204 },
    })
    renderApp('/')

    await userEvent.click(await screen.findByText('Laszlo'))
    await userEvent.click(screen.getByRole('button', { name: 'Sign out' }))

    expect(await screen.findByRole('heading', { name: 'Sign in' })).toBeInTheDocument()
    expect(calls.filter((call) => call.path === '/auth/logout')).toHaveLength(1)
  })

  it('still signs out locally when the server call fails', async () => {
    fakeApi({
      'GET /auth/state': signedIn(LAS),
      'POST /auth/logout': { status: 500, body: { error: 'internal', message: 'failed' } },
    })
    renderApp('/')

    await userEvent.click(await screen.findByText('Laszlo'))
    await userEvent.click(screen.getByRole('button', { name: 'Sign out' }))

    expect(await screen.findByRole('heading', { name: 'Sign in' })).toBeInTheDocument()
  })
})
