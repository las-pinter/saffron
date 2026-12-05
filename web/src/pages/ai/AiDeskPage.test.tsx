import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { formatMoney } from '@/lib/book'
import { formatDate, formatPercent, formatPoints, formatShare } from '@/lib/format'
import { DESK_ANSWER, DIGEST, HELD_CALL, POSITIONS, desk } from '@/test/aiFixtures'
import { fakeApi, type Call } from '@/test/fakeApi'
import { renderApp } from '@/test/renderApp'

beforeEach(() => {
  window.localStorage.clear()
})

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('AiDeskPage', () => {
  it('shows the digest, the calls, the record, and the spend', async () => {
    fakeApi(desk())
    renderApp('/ai')

    expect(await screen.findByRole('heading', { name: 'AI desk' })).toBeInTheDocument()
    expect(await screen.findByText('A calm morning for the book.')).toBeInTheDocument()
    expect(screen.getByText('Nokia carried the day.')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Nokia' })).toHaveAttribute('href', '/holdings/3')
    expect(screen.getByRole('link', { name: 'OP-Eurooppa Indeksi B' })).toBeInTheDocument()
    expect(screen.getByText(`✓ ▲ ${formatPercent('5', 1)}`)).toBeInTheDocument()
    expect(
      screen.getByText(`${formatPoints('4')} vs benchmark · as of ${formatDate('2026-11-25')}`, {
        exact: false,
      }),
    ).toBeInTheDocument()

    const record = within(screen.getByRole('region', { name: 'Track record' }))
    expect(record.getByText(formatShare('100', 0))).toBeInTheDocument()
    expect(record.getByText(/2 scored ·/)).toBeInTheDocument()
    expect(screen.getByRole('region', { name: 'AI spend' })).toHaveTextContent(
      formatMoney('10', 'EUR'),
    )
  })

  it('asks one question and shows the answer with the tools it read', async () => {
    const calls = fakeApi(desk())
    renderApp('/ai')
    const user = userEvent.setup()

    const input = await screen.findByRole('textbox', { name: 'Ask about your portfolio' })
    await user.type(input, 'How much Nokia do I hold?')
    await user.click(screen.getByRole('button', { name: 'Ask' }))

    expect(await screen.findByText(DESK_ANSWER)).toBeInTheDocument()
    expect(screen.getByText('Read: portfolio_summary')).toBeInTheDocument()
    const sent = calls.find((call) => call.path === '/portfolios/7/ask' && call.method === 'POST')
    expect((sent as Call | undefined)?.body).toEqual({
      question: 'How much Nokia do I hold?',
      search: false,
    })
  })

  it('offers web search only when the user and the provider allow it', async () => {
    const calls = fakeApi({
      ...desk(DESK_ANSWER, { web_search: true }),
      'POST /portfolios/7/ask': {
        body: {
          answer: 'Nokia rose after the report.',
          tools: [],
          sources: ['https://example.com/nokia'],
        },
      },
    })
    renderApp('/ai')

    const box = within(await screen.findByRole('region', { name: 'Ask about your portfolio' }))
    const option = box.getByRole('checkbox', { name: 'Search the web for this question' })
    expect(option).toBeEnabled()
    await userEvent.click(option)
    await userEvent.type(box.getByPlaceholderText(/Ask/), 'What is Nokia doing?')
    await userEvent.click(box.getByRole('button', { name: 'Ask' }))

    expect(await box.findByText('Nokia rose after the report.')).toBeInTheDocument()
    const sent = calls.find((call) => call.path === '/portfolios/7/ask' && call.method === 'POST')
    expect(sent?.body).toEqual({ question: 'What is Nokia doing?', search: true })
    expect(box.getByRole('link', { name: 'https://example.com/nokia' })).toHaveAttribute(
      'href',
      'https://example.com/nokia',
    )
    // The opt-in covers that one question only.
    expect(
      box.getByRole('checkbox', { name: 'Search the web for this question' }),
    ).not.toBeChecked()
  })

  it('explains why web search is off and never offers it', async () => {
    fakeApi(desk(DESK_ANSWER, { web_search_available: false }))
    renderApp('/ai')

    const box = within(await screen.findByRole('region', { name: 'Ask about your portfolio' }))
    const option = box.getByRole('checkbox', { name: 'Search the web for this question' })
    expect(option).toBeDisabled()
    expect(
      box.getByText('The configured model offers no web search; add an Exa key in Settings.'),
    ).toBeInTheDocument()
  })

  it('shows the newest call when an instrument was called more than once', async () => {
    fakeApi({
      ...desk(),
      'GET /portfolios/7/calls': {
        body: {
          calls: [
            { ...HELD_CALL, id: 3, direction: 'sell', called_at: '2026-11-25T10:00:00Z' },
            HELD_CALL,
          ],
          calibration: [],
        },
      },
    })
    renderApp('/ai')

    expect(await screen.findByText('Sell')).toBeInTheDocument()
    expect(screen.getAllByRole('link', { name: 'Nokia' })).toHaveLength(1)
  })

  it('says why the ask box is off in privacy mode', async () => {
    fakeApi(desk(DESK_ANSWER, { privacy: true }))
    renderApp('/ai')

    expect(
      await screen.findByText('Privacy mode is on, so the ask box is unavailable.'),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('textbox', { name: 'Ask about your portfolio' }),
    ).not.toBeInTheDocument()
  })

  it('clears the ask conversation on a portfolio switch', async () => {
    const base = desk()
    fakeApi({
      ...base,
      'GET /portfolios': {
        body: [
          {
            id: 7,
            name: 'Household',
            base_currency: 'EUR',
            benchmark_instrument_id: null,
            role: 'owner',
            owner: { id: 1, username: 'las', display_name: 'Laszlo' },
            created_at: '2026-11-20T09:00:00Z',
            archived_at: null,
          },
          {
            id: 8,
            name: 'Cabin',
            base_currency: 'EUR',
            benchmark_instrument_id: null,
            role: 'owner',
            owner: { id: 1, username: 'las', display_name: 'Laszlo' },
            created_at: '2026-11-20T09:00:00Z',
            archived_at: null,
          },
        ],
      },
      'GET /portfolios/8/digest': { body: null },
      'GET /portfolios/8/digest/history': { body: [] },
      'GET /portfolios/8/calls': { body: { calls: [], calibration: [] } },
      'GET /portfolios/8/positions': { body: { ...POSITIONS, positions: [] } },
    })
    renderApp('/ai')
    const user = userEvent.setup()
    await user.type(
      await screen.findByRole('textbox', { name: 'Ask about your portfolio' }),
      'How much do I hold?',
    )
    await user.click(screen.getByRole('button', { name: 'Ask' }))
    expect(await screen.findByText(DESK_ANSWER)).toBeInTheDocument()

    // The header menu's contents are hidden until opened; the button still acts.
    await user.click(screen.getByRole('button', { name: /Cabin/, hidden: true }))

    expect(await screen.findByRole('heading', { name: 'AI desk' })).toBeInTheDocument()
    expect(screen.queryByText(DESK_ANSWER)).not.toBeInTheDocument()
  })

  it('marks a failed question instead of leaving it loading', async () => {
    fakeApi({
      ...desk(),
      'POST /portfolios/7/ask': {
        status: 402,
        body: { error: 'ai_cap_reached', message: 'The monthly AI budget is spent.' },
      },
    })
    renderApp('/ai')
    const user = userEvent.setup()

    await user.type(
      await screen.findByRole('textbox', { name: 'Ask about your portfolio' }),
      'How much Nokia do I hold?',
    )
    await user.click(screen.getByRole('button', { name: 'Ask' }))

    // The banner and the failed entry both name the cause.
    expect(await screen.findAllByText('The monthly AI budget is spent.')).toHaveLength(2)
    expect(screen.queryByText('…')).not.toBeInTheDocument()
  })

  it('fills the question from a suggestion chip', async () => {
    fakeApi(desk())
    renderApp('/ai')
    const user = userEvent.setup()
    const input = await screen.findByRole('textbox', { name: 'Ask about your portfolio' })

    await user.click(
      screen.getByRole('button', { name: 'Which holding moved the most yesterday?' }),
    )

    expect(input).toHaveValue('Which holding moved the most yesterday?')
  })

  it('filters the calls by holdings and ideas', async () => {
    fakeApi(desk())
    renderApp('/ai')
    const user = userEvent.setup()
    await screen.findByRole('link', { name: 'Nokia' })

    await user.click(screen.getByRole('button', { name: 'Ideas' }))

    expect(screen.queryByRole('link', { name: 'Nokia' })).not.toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'OP-Eurooppa Indeksi B' })).toBeInTheDocument()
  })

  it("runs today's brief and shows the returned digest", async () => {
    let rewritten = false
    const calls = fakeApi({
      ...desk(),
      'POST /portfolios/7/digest/run': () => {
        rewritten = true
        return { body: { ...DIGEST, text: 'A rewritten brief.' } }
      },
      'GET /portfolios/7/digest': () => ({
        body: rewritten ? { ...DIGEST, text: 'A rewritten brief.' } : DIGEST,
      }),
    })
    renderApp('/ai')
    const user = userEvent.setup()
    expect(await screen.findByText('A calm morning for the book.')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: "Write today's brief" }))

    expect(await screen.findByText('A rewritten brief.')).toBeInTheDocument()
    expect(calls.some((call) => call.path === '/portfolios/7/digest/run')).toBe(true)
  })
})
