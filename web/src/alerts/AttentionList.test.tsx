import { act, render, screen, within } from '@testing-library/react'
import { I18nextProvider } from 'react-i18next'
import { MemoryRouter } from 'react-router'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import type { AlertView } from '@/lib/alerts'
import { amount } from '@/test/bookFixtures'
import { fakeApi, type Routes } from '@/test/fakeApi'
import { AttentionList } from './AttentionList'
import { clearUnread, publishChange } from './unread'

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

const READ: AlertView = { ...ALERT, id: 6, read_at: '2026-11-29T11:00:00Z' }

const DRAW: AlertView = {
  id: 7,
  rule_id: 10,
  kind: 'drawdown',
  portfolio_id: 7,
  instrument_id: null,
  detail: null,
  instrument_name: null,
  instrument_currency: null,
  value: '12.5',
  threshold: '10',
  fired_at: '2026-11-29T10:30:00Z',
  read_at: null,
  grade: 'act',
}

function draw(routes: Routes) {
  const calls = fakeApi({
    [`GET ${ALERTS}`]: { body: [] },
    [`GET ${ALERTS}/unread`]: { body: { count: 0 } },
    ...routes,
  })
  render(
    <I18nextProvider i18n={i18n}>
      <MemoryRouter>
        <AttentionList portfolioId={7} />
      </MemoryRouter>
    </I18nextProvider>,
  )
  return calls
}

beforeEach(() => {
  clearUnread()
})

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('AttentionList', () => {
  it('lists the unread alerts and links to the holding', async () => {
    draw({
      [`GET ${ALERTS}`]: { body: [ALERT] },
      [`GET ${ALERTS}/unread`]: { body: { count: 1 } },
    })

    const band = within(await screen.findByRole('region', { name: '1 thing needs your attention' }))
    const link = band.getByRole('link', { name: 'Nokia is 60 EUR, above 55 EUR' })
    expect(link).toHaveAttribute('href', '/holdings/3')
    expect(band.getAllByRole('link')).toHaveLength(1)
  })

  it('marks an alert to act on and leaves an informing one plain', async () => {
    draw({
      [`GET ${ALERTS}`]: { body: [ALERT, DRAW] },
      [`GET ${ALERTS}/unread`]: { body: { count: 2 } },
    })

    const band = within(await screen.findByRole('region', { name: '2 things need your attention' }))
    const [informing, acting] = band.getAllByRole('listitem')
    expect(within(acting as HTMLElement).getByText(/Act/)).toBeInTheDocument()
    expect(within(informing as HTMLElement).queryByText(/Act|Watch/)).toBeNull()
  })

  it('asks for four unread alerts', async () => {
    const many = [1, 2, 3, 4].map((n) => ({
      ...DRAW,
      id: 7 + n,
      value: String(n),
    }))
    const calls = draw({
      [`GET ${ALERTS}`]: { body: many },
      [`GET ${ALERTS}/unread`]: { body: { count: 5 } },
    })

    const band = within(await screen.findByRole('region', { name: '5 things need your attention' }))
    expect(band.getAllByRole('listitem')).toHaveLength(4)
    expect(amount(calls, ALERTS)[0]?.query).toBe('?unread=true&limit=4')
  })

  it('shows a failed read', async () => {
    draw({
      [`GET ${ALERTS}`]: {
        status: 500,
        body: { error: 'internal', message: 'the alerts are unavailable' },
      },
    })

    expect(await screen.findByText('the alerts are unavailable')).toBeInTheDocument()
  })

  it('stays quiet when every alert is read', async () => {
    draw({ [`GET ${ALERTS}`]: { body: [READ] } })

    expect(
      await screen.findByRole('region', { name: 'Nothing needs your attention' }),
    ).toBeInTheDocument()
    expect(screen.getByText('No unread alerts. Quiet days are good days.')).toBeInTheDocument()
  })

  it('re-reads its list when another panel marks an alert read', async () => {
    let read = false
    draw({
      [`GET ${ALERTS}/unread`]: () => ({ body: { count: read ? 0 : 1 } }),
      [`GET ${ALERTS}`]: () => ({ body: read ? [] : [ALERT] }),
    })
    await screen.findByRole('region', { name: '1 thing needs your attention' })

    read = true
    act(() => publishChange(7))

    expect(
      await screen.findByRole('region', { name: 'Nothing needs your attention' }),
    ).toBeInTheDocument()
  })

  it('ignores a slow read that started before a change', async () => {
    const release: Array<() => void> = []
    let unreadCalls = 0
    let listCalls = 0
    draw({
      [`GET ${ALERTS}/unread`]: () => {
        unreadCalls += 1
        if (unreadCalls === 1) {
          return new Promise((resolve) => release.push(() => resolve({ body: { count: 1 } })))
        }
        return { body: { count: 0 } }
      },
      [`GET ${ALERTS}`]: () => {
        listCalls += 1
        if (listCalls === 1) {
          return new Promise((resolve) => release.push(() => resolve({ body: [ALERT] })))
        }
        return { body: [] }
      },
    })

    // The mark-read reload answers at once and empties the band.
    act(() => publishChange(7))
    await screen.findByRole('region', { name: 'Nothing needs your attention' })

    // The older read answers late; it must not bring the alert back.
    act(() => {
      for (const resolve of release) resolve()
    })

    expect(
      await screen.findByRole('region', { name: 'Nothing needs your attention' }),
    ).toBeInTheDocument()
    expect(screen.queryByText('Nokia is 60 EUR, above 55 EUR')).toBeNull()
  })

  it('clears a failed read when a change reloads it', async () => {
    let down = true
    const failure = {
      status: 500,
      body: { error: 'internal', message: 'the alerts are unavailable' },
    }
    draw({
      [`GET ${ALERTS}/unread`]: () => (down ? failure : { body: { count: 1 } }),
      [`GET ${ALERTS}`]: () => (down ? failure : { body: [ALERT] }),
    })
    expect(await screen.findByText('the alerts are unavailable')).toBeInTheDocument()

    down = false
    act(() => publishChange(7))

    expect(
      await screen.findByRole('region', { name: '1 thing needs your attention' }),
    ).toBeInTheDocument()
    expect(screen.queryByText('the alerts are unavailable')).toBeNull()
  })
})
