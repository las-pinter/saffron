import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { fakeApi } from '@/test/fakeApi'
import { LAS, signedIn } from '@/test/fixtures'
import { renderApp } from '@/test/renderApp'
import type { AiStatus, SettingsView } from '@/lib/api'

afterEach(() => {
  vi.unstubAllGlobals()
})

function aiView(overrides: Partial<SettingsView['ai']> = {}): SettingsView['ai'] {
  return {
    provider: 'anthropic',
    anthropic_base: 'https://api.anthropic.com',
    anthropic_model: 'claude-sonnet-5-5',
    anthropic_key_set: false,
    openai_base: 'https://api.openai.com/v1',
    openai_model: '',
    openai_key_set: false,
    cap_eur: '10',
    prices: '',
    ...overrides,
  }
}

function settings(view = aiView()): SettingsView {
  return {
    ft_fallback: false,
    digest_on: false,
    discovery_on: false,
    ntfy: { url: '', topic: '', token_set: false, ready: false },
    news: { nasdaq: true, google: true },
    ai: view,
  }
}

function status(overrides: Partial<AiStatus> = {}): AiStatus {
  return {
    configured: true,
    provider: 'anthropic',
    model: 'claude-sonnet-5-5',
    cap_eur: '10',
    spent_eur: '0',
    privacy: false,
    web_search: false,
    web_search_available: true,
    endpoint_error: null,
    ...overrides,
  }
}

function api(view = aiView(), current = status(), extra = {}) {
  return {
    'GET /auth/state': signedIn(LAS),
    'GET /auth/passkeys': { body: [] },
    'GET /users': { body: [LAS] },
    'GET /settings': { body: settings(view) },
    'GET /ai/status': { body: current },
    ...extra,
  }
}

async function section() {
  renderApp('/settings')
  return within(await screen.findByRole('region', { name: 'AI assistant' }))
}

describe('AiSection', () => {
  it('shows the provider, the month spend, and the configured model', async () => {
    fakeApi(api(aiView(), status({ spent_eur: '2.5' })))
    const panel = await section()

    expect(await panel.findByText('This month: 2.5 of 10 EUR.')).toBeInTheDocument()
    expect(panel.getByLabelText('Provider')).toHaveValue('anthropic')
    expect(panel.getByLabelText('Anthropic model')).toHaveValue('claude-sonnet-5-5')
  })

  it('saves the provider and the budget', async () => {
    const calls = fakeApi(
      api(aiView(), status(), {
        'PATCH /settings': {
          body: settings(aiView({ provider: 'openai', openai_model: 'llama3', cap_eur: '5' })),
        },
      }),
    )
    const panel = await section()

    await userEvent.selectOptions(await panel.findByLabelText('Provider'), 'openai')
    await userEvent.type(panel.getByLabelText('Model'), 'llama3')
    await userEvent.clear(panel.getByLabelText('Monthly budget (EUR)'))
    await userEvent.type(panel.getByLabelText('Monthly budget (EUR)'), '5')
    await userEvent.click(panel.getByRole('button', { name: 'Save AI settings' }))

    expect(await panel.findByText('AI settings saved.')).toBeInTheDocument()
    expect(
      calls.filter((call) => call.path === '/settings' && call.method === 'PATCH')[0]?.body,
    ).toEqual({
      ai_provider: 'openai',
      ai_anthropic_base: 'https://api.anthropic.com',
      ai_anthropic_model: 'claude-sonnet-5-5',
      ai_openai_base: 'https://api.openai.com/v1',
      ai_openai_model: 'llama3',
      ai_cap_eur: '5',
      ai_prices: '',
    })
  })

  it('keeps the form open when the stored endpoint is refused', async () => {
    fakeApi(api(aiView(), status({ endpoint_error: 'insecure_url' })))
    const panel = await section()

    expect(
      await panel.findByText(
        'The stored AI endpoint cannot be used: it needs https unless it is local, and it must not carry a user name or password. Correct it below.',
      ),
    ).toBeInTheDocument()
    expect(panel.getByLabelText('Anthropic endpoint')).toHaveValue('https://api.anthropic.com')
    expect(panel.getByRole('button', { name: 'Save AI settings' })).toBeEnabled()
  })

  it('keeps the form when the status cannot be read', async () => {
    fakeApi(api(aiView(), status(), { 'GET /ai/status': { status: 500 } }))
    const panel = await section()

    expect(await panel.findByLabelText('Anthropic endpoint')).toHaveValue(
      'https://api.anthropic.com',
    )
  })

  it('sends a key only when one is typed', async () => {
    const calls = fakeApi(api(aiView(), status(), { 'PATCH /settings': { body: settings() } }))
    const panel = await section()

    await userEvent.type(await panel.findByLabelText('Anthropic API key'), 'sk-ant-1')
    await userEvent.click(panel.getByRole('button', { name: 'Save AI settings' }))

    expect(await panel.findByText('AI settings saved.')).toBeInTheDocument()
    const patches = () =>
      calls.filter((call) => call.path === '/settings' && call.method === 'PATCH')
    expect(patches()[0]?.body).toMatchObject({ ai_anthropic_key: 'sk-ant-1' })

    // The field is cleared after saving, so the next save keeps the stored key.
    await userEvent.click(panel.getByRole('button', { name: 'Save AI settings' }))
    expect(patches()[1]?.body).not.toHaveProperty('ai_anthropic_key')
  })
})
