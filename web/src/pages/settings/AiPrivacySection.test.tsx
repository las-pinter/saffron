import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { fakeApi } from '@/test/fakeApi'
import { BOB, LAS, signedIn } from '@/test/fixtures'
import { renderApp } from '@/test/renderApp'
import { aiStatus as status, settingsView as settings } from '@/test/aiFixtures'

afterEach(() => {
  vi.unstubAllGlobals()
})

function api(user = LAS, current = status(), extra = {}) {
  return {
    'GET /auth/state': signedIn(user),
    'GET /auth/passkeys': { body: [] },
    'GET /users': { body: [LAS, BOB] },
    'GET /settings': { body: settings() },
    'GET /ai/status': { body: current },
    ...extra,
  }
}

describe('AiPrivacySection', () => {
  it('turns the privacy mode on', async () => {
    const calls = fakeApi(api(LAS, status(), { 'PATCH /ai/privacy': { body: { enabled: true } } }))
    renderApp('/settings')
    const section = within(await screen.findByRole('region', { name: 'AI privacy' }))

    await userEvent.click(await section.findByLabelText('Keep EUR amounts out of my AI prompts'))

    expect(await section.findByText('Privacy mode updated.')).toBeInTheDocument()
    expect(calls.filter((call) => call.path === '/ai/privacy')[0]?.body).toEqual({ enabled: true })
    expect(section.getByLabelText('Keep EUR amounts out of my AI prompts')).toBeChecked()
  })

  it('switches the ask box web search on and explains an unavailable provider', async () => {
    const calls = fakeApi(
      api(LAS, status(), { 'PATCH /ai/web_search': { body: { enabled: true } } }),
    )
    renderApp('/settings')
    const section = within(await screen.findByRole('region', { name: 'AI privacy' }))

    await userEvent.click(await section.findByLabelText('Allow web search in the ask box'))

    expect(await section.findByText('Web search preference updated.')).toBeInTheDocument()
    expect(calls.filter((call) => call.path === '/ai/web_search')[0]?.body).toEqual({
      enabled: true,
    })
    expect(section.getByLabelText('Allow web search in the ask box')).toBeChecked()
  })

  it('keeps one notice at a time', async () => {
    fakeApi(
      api(LAS, status(), {
        'PATCH /ai/privacy': { body: { enabled: true } },
        'PATCH /ai/web_search': { body: { enabled: true } },
      }),
    )
    renderApp('/settings')
    const section = within(await screen.findByRole('region', { name: 'AI privacy' }))
    await userEvent.click(await section.findByLabelText('Keep EUR amounts out of my AI prompts'))
    expect(await section.findByText('Privacy mode updated.')).toBeInTheDocument()

    await userEvent.click(section.getByLabelText('Allow web search in the ask box'))

    expect(await section.findByText('Web search preference updated.')).toBeInTheDocument()
    expect(section.queryByText('Privacy mode updated.')).toBeNull()
  })

  it('disables the web search switch for a provider without it', async () => {
    fakeApi(api(LAS, status({ web_search_available: false })))
    renderApp('/settings')
    const section = within(await screen.findByRole('region', { name: 'AI privacy' }))

    expect(await section.findByLabelText('Allow web search in the ask box')).toBeDisabled()
    expect(
      section.getByText('The configured model offers no web search; add an Exa key to use it.'),
    ).toBeInTheDocument()
  })

  it('says so when the status cannot be read', async () => {
    fakeApi(api(LAS, status(), { 'GET /ai/status': { status: 500 } }))
    renderApp('/settings')
    const section = within(await screen.findByRole('region', { name: 'AI privacy' }))

    expect(
      await section.findByText(
        'The AI status could not be read; try again after correcting the settings.',
      ),
    ).toBeInTheDocument()
    expect(section.queryByText('Loading…')).not.toBeInTheDocument()
  })

  it('is offered to a member who is not an administrator', async () => {
    fakeApi(api(BOB))
    renderApp('/settings')

    expect(await screen.findByRole('region', { name: 'AI privacy' })).toBeInTheDocument()
    expect(screen.queryByRole('region', { name: 'AI assistant' })).not.toBeInTheDocument()
  })
})
