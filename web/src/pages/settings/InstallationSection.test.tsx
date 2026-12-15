import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { fakeApi } from '@/test/fakeApi'
import { LAS, signedIn } from '@/test/fixtures'
import { aiStatus, aiView } from '@/test/aiFixtures'
import { renderApp } from '@/test/renderApp'
import type { SettingsView } from '@/lib/api'

afterEach(() => {
  vi.unstubAllGlobals()
})

function ntfy(overrides: Partial<SettingsView['ntfy']> = {}) {
  return { url: '', topic: '', token_set: false, ready: false, ...overrides }
}

function news(overrides: Partial<SettingsView['news']> = {}) {
  return { nasdaq: true, google: true, ...overrides }
}

function settingsApi(ftFallback = false, destination = ntfy()) {
  return {
    'GET /auth/state': signedIn(LAS),
    'GET /auth/passkeys': { body: [] },
    'GET /users': { body: [LAS] },
    'GET /ai/status': { body: aiStatus() },
    'GET /settings': {
      body: {
        ft_fallback: ftFallback,
        op_funds: true,
        digest_on: false,
        discovery_on: false,
        review_on: false,
        ntfy: destination,
        news: news(),
        ai: aiView(),
      },
    },
  }
}

describe('InstallationSection', () => {
  it('turns the FT fund fallback on and reports it', async () => {
    const calls = fakeApi({
      ...settingsApi(),
      'PATCH /settings': { body: { ft_fallback: true, ntfy: ntfy(), news: news(), ai: aiView() } },
    })
    renderApp('/settings')
    const section = within(await screen.findByRole('region', { name: 'Installation' }))

    const toggle = await section.findByLabelText('Use FT markets for fund prices and breakdowns')
    expect(toggle).not.toBeChecked()
    expect(toggle).toHaveAccessibleDescription(
      "Asks FT for a fund NAV when Yahoo has none, and once a day for each fund's and ETF's region, sector, and holding weights. Keep it off until FT's terms are reviewed.",
    )
    await userEvent.click(toggle)

    expect(await section.findByText('Saved.')).toBeInTheDocument()
    expect(toggle).toBeChecked()
    expect(calls.filter((call) => call.method === 'PATCH')[0]?.body).toEqual({ ft_fallback: true })
  })

  it('turns OP fund data off and reports it', async () => {
    const calls = fakeApi({
      ...settingsApi(),
      'PATCH /settings': {
        body: {
          ft_fallback: false,
          op_funds: false,
          digest_on: false,
          discovery_on: false,
          ntfy: ntfy(),
          news: news(),
          ai: aiView(),
        },
      },
    })
    renderApp('/settings')
    const section = within(await screen.findByRole('region', { name: 'Installation' }))

    const toggle = await section.findByLabelText('Use OP fund data')
    expect(toggle).toBeChecked()
    expect(toggle).toHaveAccessibleDescription(
      "Finds OP funds that Yahoo does not list and reads their NAVs from OP's public fund list; a fund already added through Yahoo takes OP's NAV when OP lists it.",
    )
    await userEvent.click(toggle)

    expect(await section.findByText('Saved.')).toBeInTheDocument()
    expect(toggle).not.toBeChecked()
    expect(calls.filter((call) => call.method === 'PATCH')[0]?.body).toEqual({ op_funds: false })
  })

  it('turns a news source off and reports it', async () => {
    const saved = {
      ft_fallback: false,
      op_funds: true,
      digest_on: false,
      discovery_on: false,
      ntfy: ntfy(),
      news: news({ nasdaq: false }),
    }
    const calls = fakeApi({ ...settingsApi(), 'PATCH /settings': { body: saved } })
    renderApp('/settings')
    const section = within(await screen.findByRole('region', { name: 'Installation' }))

    const toggle = await section.findByLabelText('Company announcements from Nasdaq')
    expect(toggle).toBeChecked()
    await userEvent.click(toggle)

    expect(await section.findByText('Saved.')).toBeInTheDocument()
    expect(toggle).not.toBeChecked()
    expect(calls.filter((call) => call.method === 'PATCH')[0]?.body).toEqual({
      news_nasdaq: false,
    })
  })

  it('turns the discovery review on', async () => {
    const saved: SettingsView = {
      ft_fallback: false,
      op_funds: true,
      digest_on: false,
      discovery_on: true,
      review_on: false,
      ntfy: ntfy(),
      news: news(),
      ai: aiView(),
    }
    const calls = fakeApi({ ...settingsApi(), 'PATCH /settings': { body: saved } })
    renderApp('/settings')
    const section = within(await screen.findByRole('region', { name: 'Installation' }))

    const toggle = await section.findByLabelText('AI review of the discovery list')
    expect(toggle).not.toBeChecked()
    expect(toggle).toHaveAccessibleDescription(/once a day at 08:00/)
    await userEvent.click(toggle)

    expect(await section.findByText('Saved.')).toBeInTheDocument()
    expect(toggle).toBeChecked()
    expect(calls.filter((call) => call.method === 'PATCH')[0]?.body).toEqual({
      discovery_on: true,
    })
  })

  it('turns the weekly risk review on', async () => {
    const saved: SettingsView = {
      ft_fallback: false,
      op_funds: true,
      digest_on: false,
      discovery_on: false,
      review_on: true,
      ntfy: ntfy(),
      news: news(),
      ai: aiView(),
    }
    const calls = fakeApi({ ...settingsApi(), 'PATCH /settings': { body: saved } })
    renderApp('/settings')
    const section = within(await screen.findByRole('region', { name: 'Installation' }))

    const toggle = await section.findByLabelText('Weekly risk review')
    expect(toggle).not.toBeChecked()
    expect(toggle).toHaveAccessibleDescription(/Each Sunday after 22:30/)
    await userEvent.click(toggle)

    expect(await section.findByText('Saved.')).toBeInTheDocument()
    expect(toggle).toBeChecked()
    expect(calls.filter((call) => call.method === 'PATCH')[0]?.body).toEqual({
      review_on: true,
    })
  })

  it('saves the ntfy server and topic without the token', async () => {
    const saved = {
      ft_fallback: false,
      digest_on: false,
      discovery_on: false,
      ntfy: ntfy({ url: 'https://ntfy.sh', topic: 'saffron', ready: true }),
      news: news(),
    }
    const calls = fakeApi({
      ...settingsApi(),
      'PATCH /settings': { body: saved },
    })
    renderApp('/settings')
    const section = within(await screen.findByRole('region', { name: 'Installation' }))

    await userEvent.type(await section.findByLabelText('ntfy server'), 'https://ntfy.sh')
    await userEvent.type(section.getByLabelText('Topic'), 'saffron')
    await userEvent.click(section.getByRole('button', { name: 'Save' }))

    expect(await section.findByText('Saved.')).toBeInTheDocument()
    expect(calls.filter((call) => call.method === 'PATCH')[0]?.body).toEqual({
      ntfy_url: 'https://ntfy.sh',
      ntfy_topic: 'saffron',
    })
    expect(section.getByText('Pushes are on.')).toBeInTheDocument()
  })

  it('sends a test notification once the server is ready', async () => {
    const calls = fakeApi({
      ...settingsApi(false, ntfy({ url: 'https://ntfy.sh', topic: 'saffron', ready: true })),
      'POST /settings/ntfy/test': { status: 204 },
    })
    renderApp('/settings')
    const section = within(await screen.findByRole('region', { name: 'Installation' }))

    await userEvent.click(await section.findByRole('button', { name: 'Send test notification' }))

    expect(await section.findByText('Test notification sent.')).toBeInTheDocument()
    expect(
      calls.some((call) => call.method === 'POST' && call.path === '/settings/ntfy/test'),
    ).toBe(true)
  })

  it('warns that an http server sends the token in clear text', async () => {
    fakeApi({
      ...settingsApi(
        false,
        ntfy({ url: 'http://ntfy.local', topic: 'saffron', token_set: true, ready: true }),
      ),
    })
    renderApp('/settings')
    const section = within(await screen.findByRole('region', { name: 'Installation' }))

    expect(
      await section.findByText(
        'An http server carries the token in clear text; https keeps it private.',
      ),
    ).toBeInTheDocument()
  })

  it('does not test unsaved settings', async () => {
    fakeApi({
      ...settingsApi(false, ntfy({ url: 'https://ntfy.sh', topic: 'saffron', ready: true })),
    })
    renderApp('/settings')
    const section = within(await screen.findByRole('region', { name: 'Installation' }))

    const test = await section.findByRole('button', { name: 'Send test notification' })
    expect(test).toBeEnabled()
    await userEvent.type(section.getByLabelText('Topic'), '-edited')
    expect(test).toBeDisabled()
    expect(
      section.getByText('Save first: the test reaches the saved server and topic.'),
    ).toBeInTheDocument()
  })

  it('drops the saved notice once the form changes', async () => {
    const saved = {
      ft_fallback: false,
      digest_on: false,
      discovery_on: false,
      ntfy: ntfy({ url: 'https://ntfy.sh', topic: 'saffron', ready: true }),
      news: news(),
    }
    fakeApi({ ...settingsApi(), 'PATCH /settings': { body: saved } })
    renderApp('/settings')
    const section = within(await screen.findByRole('region', { name: 'Installation' }))
    await userEvent.click(await section.findByRole('button', { name: 'Save' }))
    expect(await section.findByText('Saved.')).toBeInTheDocument()

    await userEvent.type(section.getByLabelText('Topic'), '-edited')

    expect(section.queryByText('Saved.')).not.toBeInTheDocument()
  })
})
