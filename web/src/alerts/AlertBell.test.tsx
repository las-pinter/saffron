import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { AlertView } from '@/lib/alerts'
import { PORTFOLIO, amount, book } from '@/test/bookFixtures'
import { fakeApi, type Routes } from '@/test/fakeApi'
import { renderApp } from '@/test/renderApp'
import { clearUnread } from './unread'

const ALERTS = '/portfolios/7/alerts'

const ALERT: AlertView = {
  id: 5,
  rule_id: 9,
  kind: 'price_above',
  portfolio_id: 7,
  instrument_id: 3,
  detail: null,
  instrument_name: 'Nokia',
  instrument_currency: 'EUR',
  value: '60',
  threshold: '55',
  fired_at: '2026-11-29T10:00:00Z',
  read_at: null,
  grade: 'info',
}

const LINE = 'Nokia is 60 EUR, above 55 EUR'

const PORTFOLIO_ALERT: AlertView = {
  ...ALERT,
  id: 7,
  kind: 'drawdown',
  instrument_id: null,
  instrument_name: null,
  instrument_currency: null,
  value: '12.5',
  threshold: '10',
}

/** The bell's own routes over the usual book. */
function routes(extra: Routes = {}): Routes {
  return {
    ...book(),
    [`GET ${ALERTS}/unread`]: { body: { count: 1 } },
    [`GET ${ALERTS}`]: { body: [ALERT] },
    'GET /portfolios/7/alerts/rules': { body: [] },
    ...extra,
  }
}

beforeEach(() => {
  clearUnread()
  window.localStorage.clear()
})

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('AlertBell', () => {
  it('shows the unread count and the newest alert', async () => {
    fakeApi(routes())
    renderApp('/holdings')

    const summary = await screen.findByLabelText('Alerts, 1 unread')
    expect(within(summary).getByText('1')).toBeInTheDocument()
    expect(await screen.findByText(LINE)).toBeInTheDocument()
  })

  it('names the two market signals', async () => {
    const fall: AlertView = {
      ...PORTFOLIO_ALERT,
      id: 11,
      kind: 'market_fall',
      instrument_name: 'iShares Core MSCI World',
      value: '8.4',
      threshold: '7',
    }
    const vix: AlertView = {
      ...PORTFOLIO_ALERT,
      id: 12,
      kind: 'market_vix',
      instrument_name: 'CBOE Volatility Index',
      value: '35',
      threshold: '30',
    }
    fakeApi(
      routes({
        [`GET ${ALERTS}/unread`]: { body: { count: 2 } },
        [`GET ${ALERTS}`]: { body: [fall, vix] },
      }),
    )
    renderApp('/holdings')

    expect(
      await screen.findByText(
        'The benchmark iShares Core MSCI World fell 8.4% over five trading days',
      ),
    ).toBeInTheDocument()
    expect(await screen.findByText('The volatility index closed at 35')).toBeInTheDocument()
  })

  it('says when there are no alerts', async () => {
    fakeApi(
      routes({
        [`GET ${ALERTS}/unread`]: { body: { count: 0 } },
        [`GET ${ALERTS}`]: { body: [] },
      }),
    )
    renderApp('/holdings')

    await screen.findByLabelText('Alerts, 0 unread')
    expect(await screen.findByText('No alerts yet.')).toBeInTheDocument()
  })

  it('marks every alert read', async () => {
    let read = false
    const calls = fakeApi(
      routes({
        [`GET ${ALERTS}/unread`]: () => ({ body: { count: read ? 0 : 1 } }),
        [`GET ${ALERTS}`]: () => ({
          body: [{ ...ALERT, read_at: read ? '2026-11-29T11:00:00Z' : null }],
        }),
        [`POST ${ALERTS}/read`]: () => {
          read = true
          return { status: 204 }
        },
      }),
    )
    renderApp('/holdings')

    const summary = await screen.findByLabelText('Alerts, 1 unread')
    ;(summary.closest('details') as HTMLDetailsElement).open = true
    await userEvent.click(screen.getByRole('button', { name: 'Mark all read' }))

    expect(amount(calls, `${ALERTS}/read`, 'POST')).toHaveLength(1)
    expect(await screen.findByLabelText('Alerts, 0 unread')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Mark all read' })).toBeNull()
  })

  it('shows a failed read without the loading line', async () => {
    const failure = {
      status: 500,
      body: { error: 'internal', message: 'the alerts are unavailable' },
    }
    fakeApi(routes({ [`GET ${ALERTS}/unread`]: failure, [`GET ${ALERTS}`]: failure }))
    renderApp('/holdings')

    const summary = await screen.findByLabelText('Alerts, 0 unread')
    ;(summary.closest('details') as HTMLDetailsElement).open = true

    expect(await screen.findByText('the alerts are unavailable')).toBeInTheDocument()
    expect(screen.queryByText('Loading alerts…')).toBeNull()
  })

  it('ignores a slow read that started before a change', async () => {
    const release: Array<() => void> = []
    const slow = (reply: { body: unknown }) =>
      new Promise<{ body: unknown }>((resolve) => release.push(() => resolve(reply)))
    let unreadReads = 0
    let listReads = 0
    fakeApi(
      routes({
        [`GET ${ALERTS}/unread`]: () => {
          unreadReads += 1
          return unreadReads === 1 ? slow({ body: { count: 1 } }) : { body: { count: 0 } }
        },
        [`GET ${ALERTS}`]: () => {
          listReads += 1
          return listReads === 1 ? slow({ body: [ALERT] }) : { body: [] }
        },
        [`POST ${ALERTS}/run`]: { status: 204 },
      }),
    )
    renderApp('/holdings')
    const summary = await screen.findByLabelText('Alerts, 0 unread')
    ;(summary.closest('details') as HTMLDetailsElement).open = true

    // The check answers at once with the quiet state; the older read is late.
    await userEvent.click(screen.getByRole('button', { name: 'Check now' }))
    expect(await screen.findByText('No alerts yet.')).toBeInTheDocument()
    release.forEach((resolve) => resolve())

    expect(await screen.findByLabelText('Alerts, 0 unread')).toBeInTheDocument()
    expect(screen.queryByText(LINE)).toBeNull()
  })

  it('runs the alert pass on command', async () => {
    const calls = fakeApi(routes({ [`POST ${ALERTS}/run`]: { status: 204 } }))
    renderApp('/holdings')

    const summary = await screen.findByLabelText('Alerts, 1 unread')
    ;(summary.closest('details') as HTMLDetailsElement).open = true
    await userEvent.click(screen.getByRole('button', { name: 'Check now' }))

    expect(amount(calls, `${ALERTS}/run`, 'POST')).toHaveLength(1)
  })

  it('marks an alert read when it is opened', async () => {
    const calls = fakeApi(routes({ [`POST ${ALERTS}/5/read`]: { status: 204 } }))
    renderApp('/holdings')

    await screen.findByText(LINE)
    await userEvent.click(screen.getByRole('link', { name: LINE }))

    await waitFor(() => expect(amount(calls, `${ALERTS}/5/read`, 'POST')).toHaveLength(1))
  })

  it('marks a portfolio alert read from its row', async () => {
    const calls = fakeApi(
      routes({
        [`GET ${ALERTS}`]: { body: [PORTFOLIO_ALERT] },
        [`POST ${ALERTS}/7/read`]: { status: 204 },
      }),
    )
    renderApp('/holdings')

    const summary = await screen.findByLabelText('Alerts, 1 unread')
    ;(summary.closest('details') as HTMLDetailsElement).open = true
    await userEvent.click(screen.getByRole('button', { name: 'Mark read' }))

    await waitFor(() => expect(amount(calls, `${ALERTS}/7/read`, 'POST')).toHaveLength(1))
  })

  it('offers a viewer neither read action', async () => {
    fakeApi({
      ...routes({ [`GET ${ALERTS}/unread`]: { body: { count: 1 } } }),
      'GET /portfolios': { body: [{ ...PORTFOLIO, role: 'viewer' }] },
    })
    renderApp('/holdings')

    const summary = await screen.findByLabelText('Alerts, 1 unread')
    ;(summary.closest('details') as HTMLDetailsElement).open = true
    expect(screen.queryByRole('button', { name: 'Mark all read' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Check now' })).toBeNull()
  })
})
