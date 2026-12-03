import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Discover, DiscoverCandidate } from '@/lib/discover'
import { fakeApi, type Routes } from '@/test/fakeApi'
import { BOB, LAS, signedIn } from '@/test/fixtures'
import { renderApp } from '@/test/renderApp'

afterEach(() => {
  vi.unstubAllGlobals()
})

const PORTFOLIO = {
  id: 7,
  name: 'Household',
  base_currency: 'EUR',
  benchmark_instrument_id: null,
  role: 'owner',
  owner: { id: 1, username: 'las', display_name: 'Laszlo' },
  created_at: '2026-11-20T09:00:00Z',
  archived_at: null,
}

function candidate(overrides: Partial<DiscoverCandidate>): DiscoverCandidate {
  return {
    instrument_id: 1,
    name: 'Alpha ETF',
    kind: 'etf',
    isin: null,
    currency: 'EUR',
    symbol: 'ALPHA.DE',
    asset_class: 'equity',
    region: 'global',
    fee_percent: '0',
    return_6m: '10',
    drawdown: '0',
    as_of: '2026-11-24',
    checked_at: '2026-11-25T06:00:00Z',
    fit_percent: '85',
    watched: false,
    note: 'Cheap and broad.',
    ...overrides,
  }
}

const ALPHA = candidate({})
const BETA = candidate({
  instrument_id: 2,
  name: 'Beta Oyj',
  kind: 'stock',
  symbol: 'BETA.HE',
  fee_percent: null,
  return_6m: '5',
  drawdown: '10',
  fit_percent: '40',
  watched: true,
  note: null,
})
const FUND = candidate({
  instrument_id: 3,
  name: 'OP Fund',
  kind: 'fund',
  symbol: null,
  fee_percent: '0.4',
  return_6m: null,
  drawdown: null,
  as_of: null,
  checked_at: null,
  fit_percent: null,
  note: null,
})

const DISCOVER: Discover = {
  scanned_day: '2026-11-25',
  allocation: [],
  candidates: [ALPHA, BETA, FUND],
  reviewed_day: '2026-11-25',
}

function routes(): Routes {
  return {
    'GET /auth/state': signedIn(LAS),
    'GET /portfolios': { body: [PORTFOLIO] },
    'GET /portfolios/7/discover': { body: DISCOVER },
    'POST /portfolios/7/discover/watchlist': { status: 201 },
    'DELETE /portfolios/7/discover/watchlist/2': { status: 204 },
  }
}

function row(name: string): HTMLElement {
  const cell = screen.getByRole('rowheader', { name: new RegExp(name) })
  return cell.closest('tr') as HTMLElement
}

describe('the discover page', () => {
  it('ranks the candidates and shows the first note', async () => {
    fakeApi(routes())
    renderApp('/discover')

    expect(await screen.findByText(/3 candidates/)).toBeInTheDocument()
    const candidates = within(await screen.findByRole('region', { name: 'Top candidates' }))
    const rows = candidates.getAllByRole('row').slice(1)
    expect(rows[0]).toHaveTextContent('Alpha ETF')
    expect(rows[1]).toHaveTextContent('Beta Oyj')
    expect(rows[2]).toHaveTextContent('OP Fund')
    expect(within(row('Alpha ETF')).getByText('85')).toBeInTheDocument()
    expect(within(row('Beta Oyj')).getByText('40')).toBeInTheDocument()
    expect(within(row('OP Fund')).getAllByText('—').length).toBeGreaterThanOrEqual(2)
    // An unscored candidate has no fit rank.
    expect(within(row('OP Fund')).getAllByRole('cell')[0]).toHaveTextContent('—')
    expect(screen.getByText('Cheap and broad.')).toBeInTheDocument()
    expect(within(row('Alpha ETF')).getByRole('button', { name: 'Alpha ETF' })).toHaveAttribute(
      'aria-current',
      'true',
    )
  })

  it('narrows the table with the chips', async () => {
    fakeApi(routes())
    renderApp('/discover')
    const chips = within(await screen.findByRole('group', { name: 'Universe filter' }))

    await userEvent.click(chips.getByRole('button', { name: 'Stocks 1' }))
    expect(
      within(await screen.findByRole('region', { name: 'Top candidates' })).queryByText(
        'Alpha ETF',
      ),
    ).toBeNull()
    expect(row('Beta Oyj')).toBeInTheDocument()

    await userEvent.click(chips.getByRole('button', { name: 'My watchlist 1' }))
    expect(row('Beta Oyj')).toBeInTheDocument()
    expect(screen.queryByText('OP Fund')).toBeNull()

    await userEvent.click(chips.getByRole('button', { name: 'Funds 1' }))
    expect(row('OP Fund')).toBeInTheDocument()

    await userEvent.click(chips.getByRole('button', { name: 'ETFs 1' }))
    expect(row('Alpha ETF')).toBeInTheDocument()
  })

  it('adds a candidate to the watchlist and re-reads the page', async () => {
    const calls = fakeApi(routes())
    renderApp('/discover')
    await userEvent.click(await screen.findByRole('button', { name: 'Alpha ETF' }))

    await userEvent.click(screen.getByRole('button', { name: 'Add to watchlist' }))

    const posted = calls.find((call) => call.method === 'POST')
    expect(posted?.path).toBe('/portfolios/7/discover/watchlist')
    expect(posted?.body).toEqual({ instrument_id: 1 })
    expect(
      calls.filter((call) => call.method === 'GET' && call.path === '/portfolios/7/discover'),
    ).toHaveLength(2)
    expect(await screen.findByText('Added to the watchlist.')).toBeInTheDocument()
  })

  it('shows a failed watch as an alert and keeps the panel as it was', async () => {
    const calls = fakeApi({
      ...routes(),
      'POST /portfolios/7/discover/watchlist': {
        status: 500,
        body: { error: 'internal', message: 'the watchlist write failed' },
      },
    })
    renderApp('/discover')
    await userEvent.click(await screen.findByRole('button', { name: 'Alpha ETF' }))

    await userEvent.click(screen.getByRole('button', { name: 'Add to watchlist' }))

    const panel = within(await screen.findByRole('complementary', { name: 'Candidate detail' }))
    expect(await panel.findByRole('alert')).toHaveTextContent('the watchlist write failed')
    expect(panel.getByRole('button', { name: 'Add to watchlist' })).toBeEnabled()
    expect(
      calls.filter((call) => call.method === 'GET' && call.path === '/portfolios/7/discover'),
    ).toHaveLength(1)
  })

  it('does not offer the watchlist to a viewer', async () => {
    const calls = fakeApi({
      ...routes(),
      'GET /portfolios': { body: [{ ...PORTFOLIO, role: 'viewer' }] },
    })
    renderApp('/discover')

    const panel = within(await screen.findByRole('complementary', { name: 'Candidate detail' }))
    expect(panel.getByRole('button', { name: 'Add to watchlist' })).toBeDisabled()
    expect(panel.getByText(/shared with you as a viewer/)).toBeInTheDocument()
    expect(calls.some((call) => call.method === 'POST')).toBe(false)
  })

  it('shows a failed read as an alert instead of waiting forever', async () => {
    fakeApi({
      ...routes(),
      'GET /portfolios/7/discover': {
        status: 500,
        body: { error: 'internal', message: 'the scan read failed' },
      },
    })
    renderApp('/discover')

    expect(await screen.findByText('the scan read failed')).toBeInTheDocument()
    expect(screen.queryByText('Loading…')).toBeNull()
  })

  it('removes a watched candidate from the watchlist', async () => {
    const calls = fakeApi(routes())
    renderApp('/discover')
    await userEvent.click(await screen.findByRole('button', { name: 'Beta Oyj' }))
    expect(screen.getByText(/did not cover this candidate/)).toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: 'Remove from watchlist' }))

    expect(
      calls.some((call) => call.method === 'DELETE' && call.path.endsWith('/watchlist/2')),
    ).toBe(true)
  })

  it('keeps the confirmation when the watchlist filter empties the table', async () => {
    let unwatched = false
    fakeApi({
      ...routes(),
      'GET /portfolios/7/discover': () => ({
        body: {
          ...DISCOVER,
          candidates: unwatched ? [ALPHA, { ...BETA, watched: false }, FUND] : DISCOVER.candidates,
        },
      }),
      'DELETE /portfolios/7/discover/watchlist/2': () => {
        unwatched = true
        return { status: 204 }
      },
    })
    renderApp('/discover')
    const chips = within(await screen.findByRole('group', { name: 'Universe filter' }))
    await userEvent.click(chips.getByRole('button', { name: 'My watchlist 1' }))

    await userEvent.click(screen.getByRole('button', { name: 'Remove from watchlist' }))

    expect(await screen.findByText('Removed from the watchlist.')).toBeInTheDocument()
    expect(screen.getByText('No candidate matches this filter.')).toBeInTheDocument()
  })

  it('runs the daily scan on demand and re-reads the page', async () => {
    const calls = fakeApi({ ...routes(), 'POST /discover/scan': { body: { scanned: 3 } } })
    renderApp('/discover')

    await userEvent.click(await screen.findByRole('button', { name: 'Scan now' }))

    expect(await screen.findByText('Scanned 3 instruments.')).toBeInTheDocument()
    expect(calls.some((call) => call.method === 'POST' && call.path === '/discover/scan')).toBe(
      true,
    )
    expect(calls.filter((call) => call.path === '/portfolios/7/discover').length).toBeGreaterThan(1)
  })

  it('shows a failed scan', async () => {
    fakeApi({
      ...routes(),
      'POST /discover/scan': {
        status: 500,
        body: { error: 'internal', message: 'the scan is unavailable' },
      },
    })
    renderApp('/discover')

    await userEvent.click(await screen.findByRole('button', { name: 'Scan now' }))

    expect(await screen.findByText('the scan is unavailable')).toBeInTheDocument()
  })

  it('does not offer the scan to a member', async () => {
    fakeApi({ ...routes(), 'GET /auth/state': signedIn(BOB) })
    renderApp('/discover')

    await screen.findByText(/3 candidates/)
    expect(screen.queryByRole('button', { name: 'Scan now' })).toBeNull()
  })
})
