import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { I18nextProvider } from 'react-i18next'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import { todayIso } from '@/lib/format'
import type { Scan, ScanMatch } from '@/lib/scan'
import { fakeApi, type Routes } from '@/test/fakeApi'
import { PORTFOLIO } from '@/test/bookFixtures'
import { ScanSection } from './ScanSection'

/** A scan asked for today, with one event that names a held share. */
function scan(overrides: Partial<Scan> = {}): Scan {
  return {
    id: 11,
    asked_on: todayIso(),
    asked_at: '2026-12-13T09:00:00Z',
    model: 'mock-model',
    summary: 'Trade friction between two large economies.',
    scanned_today: true,
    findings: [
      {
        id: 21,
        headline: 'New tariffs on machinery',
        detail: 'Two governments raised tariffs on the other’s machinery imports.',
        regions: ['europe'],
        sectors: ['industrials'],
        currencies: ['eur'],
        severity: 'high',
        matched: [
          {
            instrument_id: 3,
            name: 'Nokia',
            percent: '40',
            confirmed: false,
            has_reason: true,
            broken: false,
          },
        ],
      },
    ],
    ...overrides,
  }
}

function renderSection(canWrite = true) {
  render(
    <I18nextProvider i18n={i18n}>
      <ScanSection portfolio={PORTFOLIO} canWrite={canWrite} />
    </I18nextProvider>,
  )
}

/** The read, the ask, and one confirmation. */
function routes(answer: Scan): Routes {
  return {
    'GET /portfolios/7/scan': { body: answer },
    'POST /portfolios/7/scan': { status: 201, body: answer },
    'POST /portfolios/7/scans/11/findings/21/confirm': { body: confirmed() },
  }
}

/** The scan's one match, with `fields` changed. */
function withHit(fields: Partial<ScanMatch>): Scan {
  const stored = scan()
  return {
    ...stored,
    findings: stored.findings.map((finding) => ({
      ...finding,
      matched: finding.matched.map((hit) => ({ ...hit, ...fields })),
    })),
  }
}

/** The same scan, with the finding confirmed for Nokia. */
function confirmed(): Scan {
  const stored = scan()
  return {
    ...stored,
    findings: stored.findings.map((finding) => ({
      ...finding,
      matched: finding.matched.map((hit) => ({ ...hit, confirmed: true, broken: true })),
    })),
  }
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('ScanSection', () => {
  it('shows the stored events, their tags, and the holdings they touch', async () => {
    fakeApi(routes(scan()))
    renderSection()

    expect(await screen.findByText('New tariffs on machinery')).toBeInTheDocument()
    expect(screen.getByText('Trade friction between two large economies.')).toBeInTheDocument()
    // The event's severity, and its region, sector, and currency keys.
    expect(screen.getByText('High')).toBeInTheDocument()
    expect(screen.getByText('Europe · industrials · eur')).toBeInTheDocument()
    // The matched holding carries its share of the portfolio.
    expect(screen.getByText('Nokia (40% of the portfolio)')).toBeInTheDocument()
    // The card calls itself speculation.
    expect(screen.getByText(/speculation, not a forecast/u)).toBeInTheDocument()
    // Today's scan is used, so the ask waits for tomorrow.
    expect(screen.getByRole('button', { name: 'Scan now' })).toBeDisabled()
    expect(screen.getByText(/One scan a day/u)).toBeInTheDocument()
  })

  it('offers no confirmation for a holding with no written reason', async () => {
    const stored = withHit({ has_reason: false })
    fakeApi(routes(stored))
    renderSection()

    expect(await screen.findByText('No written reason to break')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Confirm for Nokia' })).toBeNull()
  })

  it('stops saying broken once the owner restores the reason', async () => {
    // The confirmation stands, but the reason is no longer broken.
    const restored = withHit({ confirmed: true, broken: false })
    fakeApi(routes(restored))
    renderSection()

    expect(await screen.findByText('Nokia (40% of the portfolio)')).toBeInTheDocument()
    expect(screen.queryByText('Reason marked broken')).toBeNull()
    expect(screen.getByRole('button', { name: 'Confirm for Nokia' })).toBeInTheDocument()
  })

  it('shows the stored scan when another tab spent the day', async () => {
    const stored = scan()
    let reads = 0
    fakeApi({
      // No scan on the first read; the ask finds one already there.
      'GET /portfolios/7/scan': () => {
        reads += 1
        return reads === 1 ? { status: 404 } : { body: stored }
      },
      'POST /portfolios/7/scan': {
        status: 409,
        body: { error: 'scan_exists', message: 'this portfolio has already been scanned today' },
      },
    })
    renderSection()
    await userEvent.click(await screen.findByRole('button', { name: 'Scan now' }))

    expect(await screen.findByText('New tariffs on machinery')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Scan now' })).toBeDisabled()
    expect(screen.queryByText(/already been scanned/u)).toBeNull()
  })

  it('asks for a scan and shows what came back', async () => {
    // Nothing stored yet, so the ask is available; the answer is today's scan.
    const calls = fakeApi({ 'POST /portfolios/7/scan': { status: 201, body: scan() } })
    renderSection()

    await userEvent.click(await screen.findByRole('button', { name: 'Scan now' }))

    expect(await screen.findByText('New tariffs on machinery')).toBeInTheDocument()
    // The scan is now today's, so the ask waits for tomorrow.
    expect(screen.getByRole('button', { name: 'Scan now' })).toBeDisabled()
    const sent = calls.find((call) => call.method === 'POST' && call.path === '/portfolios/7/scan')
    expect(sent).toBeDefined()
  })

  it('confirms a finding for one holding and shows the reason broken', async () => {
    const calls = fakeApi(routes(scan()))
    renderSection()

    await userEvent.click(await screen.findByRole('button', { name: 'Confirm for Nokia' }))

    expect(await screen.findByText('Reason marked broken')).toBeInTheDocument()
    const sent = calls.find((call) => call.method === 'POST' && call.path.includes('/confirm'))
    expect(sent?.body).toEqual({ instrument_id: 3 })
  })

  it('offers a viewer neither the ask nor a confirmation', async () => {
    fakeApi(routes(scan()))
    renderSection(false)

    expect(await screen.findByText('New tariffs on machinery')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Scan now' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Confirm for Nokia' })).toBeNull()
    // A stored finding is still readable.
    expect(screen.getByText('Nokia (40% of the portfolio)')).toBeInTheDocument()
  })

  it('says no scan exists yet when none was asked for', async () => {
    // An unmatched route answers 404, which the read maps to "none".
    fakeApi({})
    renderSection()

    expect(await screen.findByText(/No scan yet/u)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Scan now' })).toBeEnabled()
  })
})
