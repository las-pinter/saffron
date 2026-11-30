import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { I18nextProvider } from 'react-i18next'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import { HELD_CALL } from '@/test/aiFixtures'
import { fakeApi } from '@/test/fakeApi'
import { AiSection } from './AiSection'

function renderSection(canWrite = true) {
  render(
    <I18nextProvider i18n={i18n}>
      <AiSection portfolioId={7} instrumentId={3} canWrite={canWrite} />
    </I18nextProvider>,
  )
}

function routes() {
  return {
    'GET /portfolios/7/calls': { body: { calls: [HELD_CALL], calibration: [] } },
    'POST /portfolios/7/instruments/3/call': {
      body: { ...HELD_CALL, id: 9, direction: 'sell', confidence: 'medium' },
    },
  }
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('AiSection', () => {
  it('shows the newest call, its reasons, and its invalidation', async () => {
    fakeApi(routes())
    renderSection()

    expect(await screen.findByRole('heading', { name: 'Buy' })).toBeInTheDocument()
    expect(screen.getByText('The order book is full.')).toBeInTheDocument()
    expect(screen.getByText('A close below the average cost.')).toBeInTheDocument()
    expect(screen.getByText(/Opinion, not financial advice/)).toBeInTheDocument()
    expect(screen.getByText(/Judged at .*as of/)).toBeInTheDocument()
  })

  it('asks for a call and shows the fresh one', async () => {
    const calls = fakeApi(routes())
    renderSection()
    const user = userEvent.setup()

    // The card replaces the empty state once the calls arrive, so click after it.
    expect(await screen.findByRole('heading', { name: 'Buy' })).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Ask AI for a call' }))

    expect(
      calls.some(
        (call) => call.method === 'POST' && call.path === '/portfolios/7/instruments/3/call',
      ),
    ).toBe(true)
    expect(await screen.findByRole('heading', { name: 'Sell' })).toBeInTheDocument()
  })

  it('lists the earlier calls under the newest', async () => {
    fakeApi({
      ...routes(),
      'GET /portfolios/7/calls': {
        body: {
          calls: [
            HELD_CALL,
            {
              ...HELD_CALL,
              id: 8,
              direction: 'hold',
              called_at: '2026-11-20T10:00:00Z',
              scores: [],
            },
          ],
          calibration: [],
        },
      },
    })
    renderSection()

    expect(await screen.findByRole('heading', { name: 'Earlier AI calls' })).toBeInTheDocument()
    expect(screen.getByText('Hold')).toBeInTheDocument()
  })

  it('a viewer sees the call but cannot ask for one', async () => {
    fakeApi(routes())
    renderSection(false)

    expect(await screen.findByRole('heading', { name: 'Buy' })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Ask AI for a call' })).not.toBeInTheDocument()
  })
})
