import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { fakeApi } from '@/test/fakeApi'
import { LAS, signedIn } from '@/test/fixtures'
import { formatMoney } from '@/lib/book'
import { renderApp } from '@/test/renderApp'
import { aiStatus as status, aiView, settingsView as settings } from '@/test/aiFixtures'

afterEach(() => {
  vi.unstubAllGlobals()
})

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

/** The month-spend line for one spent figure against the default cap. */
function spend(spent: string) {
  return `This month: ${formatMoney(spent, 'EUR')} of ${formatMoney('10', 'EUR')}.`
}

describe('AiSection', () => {
  it('shows the provider, the month spend, and the configured model', async () => {
    fakeApi(api(aiView(), status({ spent_eur: '2.5' })))
    const panel = await section()

    expect(
      await panel.findByText(
        `This month: ${formatMoney('2.5', 'EUR')} of ${formatMoney('10', 'EUR')}.`,
      ),
    ).toBeInTheDocument()
    expect(panel.getByLabelText('Provider')).toHaveValue('anthropic')
    expect(panel.getByLabelText('Anthropic model')).toHaveValue('claude-sonnet-5-5')
  })

  it('reads the AI status again after a save', async () => {
    let reads = 0
    const calls = fakeApi(
      api(aiView(), status({ spent_eur: '2.5' }), {
        'GET /ai/status': () => {
          reads += 1
          return { body: status({ spent_eur: reads === 1 ? '2.5' : '7.5' }) }
        },
        'PATCH /settings': { body: settings(aiView({ cap_eur: '5' })) },
      }),
    )
    const panel = await section()

    expect(await panel.findByText(spend('2.5'))).toBeInTheDocument()
    await userEvent.click(panel.getByRole('button', { name: 'Save AI settings' }))

    expect(await panel.findByText('AI settings saved.')).toBeInTheDocument()
    expect(await panel.findByText(spend('7.5'))).toBeInTheDocument()
    expect(calls.filter((call) => call.path === '/ai/status')).toHaveLength(2)
  })

  it('keeps the newest status when the first read answers late', async () => {
    const release: Array<() => void> = []
    let reads = 0
    fakeApi(
      api(aiView(), status({ spent_eur: '2.5' }), {
        'GET /ai/status': () => {
          reads += 1
          if (reads === 1) {
            return new Promise((resolve) =>
              release.push(() => resolve({ body: status({ spent_eur: '2.5' }) })),
            )
          }
          return { body: status({ spent_eur: '7.5' }) }
        },
        'PATCH /settings': { body: settings(aiView({ cap_eur: '5' })) },
      }),
    )
    const panel = await section()

    // The save's own read answers first with the newer figure.
    await userEvent.click(await panel.findByRole('button', { name: 'Save AI settings' }))
    expect(await panel.findByText(spend('7.5'))).toBeInTheDocument()

    // The page's first read answers after it; the older figure must not return.
    release.forEach((resolve) => resolve())
    await waitFor(() => expect(panel.queryByText(spend('2.5'))).toBeNull())
    expect(panel.getByText(spend('7.5'))).toBeInTheDocument()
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
      ai_opencode_base: 'https://opencode.ai/inference/go/openai/v1',
      ai_opencode_model: '',
      ai_exa_base: 'https://api.exa.ai',
      ai_scheduled_search: false,
      ai_search_price_eur: '0.005',
      ai_cap_eur: '5',
      ai_prices: '',
      ai_reply_budget_digest: '',
      ai_reply_budget_call: '',
      ai_reply_budget_news: '',
      ai_reply_budget_ask: '',
      ai_reply_budget_discovery: '',
      ai_reply_budget_formula: '',
      ai_reply_budget_outlook: '',
      ai_reply_budget_scan: '',
      ai_reply_budget_review: '',
    })
  })

  it('shows each reply budget and sends the stored values', async () => {
    const calls = fakeApi(
      api(aiView(), status(), {
        'PATCH /settings': { body: settings(aiView({ reply_budget_digest: '2500' })) },
      }),
    )
    const panel = await section()

    const digest = await panel.findByLabelText('Daily brief budget')
    expect(digest).toHaveValue('')
    expect(digest).toHaveAttribute('placeholder', '2000')
    expect(panel.getByLabelText('Instrument call budget')).toHaveAttribute('placeholder', '1200')
    expect(panel.getByLabelText('News impact budget')).toHaveAttribute('placeholder', '1000')
    expect(panel.getByLabelText('Ask box budget')).toHaveAttribute('placeholder', '2000')
    expect(panel.getByLabelText('Discovery review budget')).toHaveAttribute('placeholder', '2000')
    expect(panel.getByLabelText('Formula suggestion budget')).toHaveAttribute('placeholder', '800')
    expect(panel.getByLabelText('Outlook budget')).toHaveAttribute('placeholder', '1500')
    expect(panel.getByLabelText('World scan budget')).toHaveAttribute('placeholder', '2000')
    expect(panel.getByLabelText('Weekly review budget')).toHaveAttribute('placeholder', '800')

    await userEvent.type(digest, '2500')
    await userEvent.type(panel.getByLabelText('Weekly review budget'), '650')
    await userEvent.click(panel.getByRole('button', { name: 'Save AI settings' }))

    expect(await panel.findByText('AI settings saved.')).toBeInTheDocument()
    expect(
      calls.filter((call) => call.path === '/settings' && call.method === 'PATCH')[0]?.body,
    ).toMatchObject({
      ai_reply_budget_digest: '2500',
      ai_reply_budget_call: '',
      ai_reply_budget_review: '650',
    })
  })

  it('saves the Exa key, endpoint, scheduled switch, and search price', async () => {
    const calls = fakeApi(
      api(aiView(), status(), {
        'PATCH /settings': {
          body: settings(
            aiView({ exa_key_set: true, scheduled_search: true, search_price_eur: '0.01' }),
          ),
        },
      }),
    )
    const panel = await section()

    await userEvent.type(await panel.findByLabelText('Exa API key'), 'exa-secret')
    const endpoint = panel.getByLabelText('Exa endpoint')
    await userEvent.clear(endpoint)
    await userEvent.type(endpoint, 'https://exa-proxy.test')
    await userEvent.click(panel.getByLabelText('Let the AI jobs search the web'))
    await userEvent.clear(panel.getByLabelText('Price per search (EUR)'))
    await userEvent.type(panel.getByLabelText('Price per search (EUR)'), '0.01')
    await userEvent.click(panel.getByRole('button', { name: 'Save AI settings' }))

    expect(await panel.findByText('AI settings saved.')).toBeInTheDocument()
    expect(
      calls.filter((call) => call.path === '/settings' && call.method === 'PATCH')[0]?.body,
    ).toMatchObject({
      ai_exa_key: 'exa-secret',
      ai_exa_base: 'https://exa-proxy.test',
      ai_scheduled_search: true,
      ai_search_price_eur: '0.01',
    })
  })

  it('refuses a search price over the maximum without saving', async () => {
    const calls = fakeApi(api())
    const panel = await section()

    const price = await panel.findByLabelText('Price per search (EUR)')
    await userEvent.clear(price)
    await userEvent.type(price, '1.5')
    await userEvent.click(panel.getByRole('button', { name: 'Save AI settings' }))

    expect(
      await panel.findByText('The search price is an amount in EUR from 0 to 1.'),
    ).toBeInTheDocument()
    expect(
      calls.filter((call) => call.path === '/settings' && call.method === 'PATCH'),
    ).toHaveLength(0)
  })

  it('refuses a reply budget out of range without saving', async () => {
    const calls = fakeApi(api())
    const panel = await section()

    const news = await panel.findByLabelText('News impact budget')
    await userEvent.type(news, '9000')
    await userEvent.click(panel.getByRole('button', { name: 'Save AI settings' }))

    expect(
      await panel.findByText('A reply budget is a whole number from 1 to 8000 tokens.'),
    ).toBeInTheDocument()
    expect(news).toHaveAttribute('aria-invalid', 'true')
    expect(
      calls.filter((call) => call.path === '/settings' && call.method === 'PATCH'),
    ).toHaveLength(0)
  })

  it('clears a budget error as soon as the value changes', async () => {
    fakeApi(api())
    const panel = await section()

    const news = await panel.findByLabelText('News impact budget')
    await userEvent.type(news, '9000')
    await userEvent.click(panel.getByRole('button', { name: 'Save AI settings' }))
    expect(
      await panel.findByText('A reply budget is a whole number from 1 to 8000 tokens.'),
    ).toBeInTheDocument()

    await userEvent.clear(news)
    await userEvent.type(news, '2500')

    expect(news).not.toHaveAttribute('aria-invalid')
    expect(panel.getByText('Empty uses the default of 1000 tokens.')).toBeInTheDocument()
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

  it('removes a stored key and reads the status again', async () => {
    let reads = 0
    const calls = fakeApi(
      api(aiView({ anthropic_key_set: true }), status({ spent_eur: '2.5' }), {
        'GET /ai/status': () => {
          reads += 1
          return { body: status({ spent_eur: reads === 1 ? '2.5' : '7.5' }) }
        },
        'PATCH /settings': { body: settings(aiView()) },
      }),
    )
    const panel = await section()

    await userEvent.click(
      await panel.findByRole('button', { name: 'Remove the saved Anthropic key' }),
    )

    expect(await panel.findByText('AI settings saved.')).toBeInTheDocument()
    expect(await panel.findByText(spend('7.5'))).toBeInTheDocument()
    expect(
      calls.filter((call) => call.path === '/settings' && call.method === 'PATCH')[0]?.body,
    ).toEqual({ ai_anthropic_key: '' })
  })

  it('saves the OpenCode Go provider and key', async () => {
    const calls = fakeApi(
      api(aiView(), status(), {
        'PATCH /settings': {
          body: settings(aiView({ provider: 'opencode-go', opencode_model: 'a-go-model' })),
        },
      }),
    )
    const panel = await section()

    await userEvent.selectOptions(await panel.findByLabelText('Provider'), 'opencode-go')
    await userEvent.type(panel.getByLabelText('OpenCode Go model'), 'a-go-model')
    await userEvent.type(panel.getByLabelText('OpenCode Go API key'), 'go-key')
    await userEvent.click(panel.getByRole('button', { name: 'Save AI settings' }))

    expect(await panel.findByText('AI settings saved.')).toBeInTheDocument()
    expect(
      calls.filter((call) => call.path === '/settings' && call.method === 'PATCH')[0]?.body,
    ).toMatchObject({
      ai_provider: 'opencode-go',
      ai_opencode_base: 'https://opencode.ai/inference/go/openai/v1',
      ai_opencode_model: 'a-go-model',
      ai_opencode_key: 'go-key',
    })
  })

  it('removes an OpenCode Go key and reads the status again', async () => {
    const calls = fakeApi(
      api(aiView({ opencode_key_set: true }), status(), {
        'PATCH /settings': { body: settings(aiView()) },
      }),
    )
    const panel = await section()

    await userEvent.click(
      await panel.findByRole('button', { name: 'Remove the saved OpenCode Go key' }),
    )

    expect(await panel.findByText('AI settings saved.')).toBeInTheDocument()
    expect(
      calls.filter((call) => call.path === '/settings' && call.method === 'PATCH')[0]?.body,
    ).toEqual({ ai_opencode_key: '' })
  })

  it('names each remove-key action after its provider', async () => {
    fakeApi(api(aiView({ anthropic_key_set: true, openai_key_set: true, opencode_key_set: true })))
    const panel = await section()

    expect(
      await panel.findByRole('button', { name: 'Remove the saved Anthropic key' }),
    ).toBeInTheDocument()
    expect(panel.getByRole('button', { name: 'Remove the saved OpenAI key' })).toBeInTheDocument()
    expect(
      panel.getByRole('button', { name: 'Remove the saved OpenCode Go key' }),
    ).toBeInTheDocument()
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
