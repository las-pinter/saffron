import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { formatMoney } from '@/lib/book'
import { formatDate, formatPercent, formatPoints, formatShare } from '@/lib/format'
import { rangeQuery, type Positions } from '@/lib/performance'
import { ACCOUNT, NOKIA, PORTFOLIO } from '@/test/bookFixtures'
import { fakeApi } from '@/test/fakeApi'
import { LAS, BOB, signedIn } from '@/test/fixtures'
import { renderApp } from '@/test/renderApp'
import { PERFORMANCE, POSITIONS, report } from '@/test/reportFixtures'

/** `text` as a regular expression that matches it literally. */
function literal(text: string): RegExp {
  return new RegExp(text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'))
}

beforeEach(() => {
  window.localStorage.clear()
})

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('OverviewPage', () => {
  it('shows every figure the report returns', async () => {
    fakeApi(report())
    renderApp('/')

    // The view remounts once the portfolio arrives, so read the heading after it settles.
    const worth = within(await screen.findByRole('region', { name: 'Net worth' }))
    expect(screen.getByRole('heading', { name: 'Overview' })).toBeInTheDocument()
    expect(await worth.findByText(formatMoney(POSITIONS.total, 'EUR'))).toBeInTheDocument()
    expect(
      worth.getByText(`Holdings ${formatMoney('600', 'EUR')} · Cash ${formatMoney('500', 'EUR')}`),
    ).toBeInTheDocument()
    // Today's change and its percent, the TWR, the XIRR, and the benchmark gap.
    expect(
      worth.getByText(literal(formatMoney(PERFORMANCE.day_change_value, 'EUR'))),
    ).toBeInTheDocument()
    expect(
      worth.getByText(literal(formatPercent(PERFORMANCE.day_change_percent))),
    ).toBeInTheDocument()
    expect(worth.getByText(formatPercent(PERFORMANCE.twr_percent))).toBeInTheDocument()
    expect(worth.getByText(formatPercent(PERFORMANCE.xirr_percent))).toBeInTheDocument()
    // The server's XIRR follows the requested range, so the label says so.
    expect(worth.getByText('XIRR, range')).toBeInTheDocument()
    expect(worth.getByText(literal(formatPoints('-1.3')))).toBeInTheDocument()

    const holdings = within(await screen.findByRole('region', { name: 'Holdings' }))
    expect(await holdings.findByRole('link', { name: 'Nokia' })).toHaveAttribute(
      'href',
      '/holdings/3',
    )
    const row = POSITIONS.positions[0]!
    expect(holdings.getByText(formatMoney(row.value, POSITIONS.base_currency))).toBeInTheDocument()
    expect(holdings.getByText(literal(formatPercent(row.day_change_percent)))).toBeInTheDocument()
    expect(holdings.getByText(formatShare(row.weight_percent))).toBeInTheDocument()

    const allocation = within(await screen.findByRole('region', { name: 'Allocation vs target' }))
    expect(allocation.getByText('Equities')).toBeInTheDocument()
    expect(allocation.getByText('Cash and savings')).toBeInTheDocument()
    expect(allocation.getByText(formatShare('54.5454'))).toBeInTheDocument()
    expect(allocation.getByText('/ 70%')).toBeInTheDocument()
    expect(allocation.getByText(/Regions: .*Europe 54\.55.*Global 45\.45/)).toBeInTheDocument()
  })

  it('maps the exposure and names the funds it cannot break down', async () => {
    fakeApi(report())
    renderApp('/')

    const exposure = within(await screen.findByRole('region', { name: 'Exposure' }))
    expect(await exposure.findByText('By region')).toBeInTheDocument()
    expect(exposure.getByText('Equities')).toBeInTheDocument()
    expect(exposure.getByText('North America')).toBeInTheDocument()
    expect(exposure.getByText('Apple Inc.')).toBeInTheDocument()
    expect(exposure.getByText(/Not broken down: Nokia/)).toBeInTheDocument()
  })

  it('shows a failed exposure read as an error', async () => {
    fakeApi({
      ...report(),
      'GET /portfolios/7/exposure': {
        status: 500,
        body: { error: 'internal', message: 'the map could not be built' },
      },
    })
    renderApp('/')

    const exposure = within(await screen.findByRole('region', { name: 'Exposure' }))
    expect(await exposure.findByText('the map could not be built')).toBeInTheDocument()
    expect(exposure.queryByText('No holdings to map yet.')).toBeNull()
  })

  it('warns when the cash behind the net worth is overdrawn', async () => {
    const positions = { ...POSITIONS, total: '-50', cash_value: '-650' }
    fakeApi({ ...report(), 'GET /portfolios/7/positions': { body: positions } })
    renderApp('/')

    const worth = within(await screen.findByRole('region', { name: 'Net worth' }))
    expect(
      await worth.findByText(
        `Holdings ${formatMoney('600', 'EUR')} · Cash ${formatMoney('-650', 'EUR')}`,
      ),
    ).toBeInTheDocument()
    expect(
      worth.getByText('Cash is overdrawn. Record the deposits that funded these purchases.'),
    ).toBeInTheDocument()
  })

  it('shows the value change beside the percent, and the legend', async () => {
    fakeApi(report())
    renderApp('/')

    const holdings = within(await screen.findByRole('region', { name: 'Holdings' }))
    const row = POSITIONS.positions[0]!
    expect(
      await holdings.findByText(literal(formatMoney(row.day_change_value ?? '0', 'EUR'))),
    ).toBeInTheDocument()
    const worth = within(screen.getByRole('region', { name: 'Net worth' }))
    expect(worth.getByText('Portfolio')).toBeInTheDocument()
    expect(worth.getByText('Benchmark')).toBeInTheDocument()
  })

  it('explains each holding and allocation figure on demand', async () => {
    fakeApi(report())
    renderApp('/')
    const holdings = within(await screen.findByRole('region', { name: 'Holdings' }))
    const allocation = within(await screen.findByRole('region', { name: 'Allocation vs target' }))

    const explanations = [
      {
        scope: holdings,
        button: 'About Value',
        text: "The holding's value in the portfolio currency, using the latest price and exchange rate.",
      },
      {
        scope: holdings,
        button: 'About Today',
        text: "The holding's value change since the previous close.",
      },
      {
        scope: holdings,
        button: 'About Weight',
        text: "The holding's share of the portfolio's net worth. When the net value is smaller than the holdings' value, its share of the holdings' value instead.",
      },
      {
        scope: allocation,
        button: 'About Allocation vs target',
        text: "Each asset class's share of the invested value. The tick marks your target.",
      },
      {
        scope: allocation,
        button: 'About Regions',
        text: "Each region's share of the invested value.",
      },
    ]
    for (const { scope, button, text } of explanations) {
      await userEvent.click(scope.getByRole('button', { name: button }))

      expect(await screen.findByText(text)).toBeInTheDocument()
      await userEvent.keyboard('{Escape}')
    }
  })

  it('warns about a valuation gap in the range', async () => {
    fakeApi({
      ...report(),
      'GET /portfolios/7/performance': {
        body: {
          ...PERFORMANCE,
          unpriced_instruments: [5],
          unpriced_currencies: ['USD'],
        },
      },
    })
    renderApp('/')

    expect(
      await screen.findByText('One holding has no price and counts as zero.'),
    ).toBeInTheDocument()
    expect(
      screen.getByText('No exchange rate is known for USD, so those values counted as zero.'),
    ).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'About Unpriced figures' }))
    expect(
      await screen.findByText(
        'Holdings with no price, and currencies with no exchange rate, count as zero in these figures.',
      ),
    ).toBeInTheDocument()
  })

  it('marks a stale price in the holdings table', async () => {
    const row = POSITIONS.positions[0]!
    fakeApi({
      ...report(),
      'GET /portfolios/7/positions': {
        body: {
          ...POSITIONS,
          positions: [{ ...row, latest_price: { ...NOKIA.latest_price, stale: true } }],
        },
      },
    })
    renderApp('/')

    const holdings = within(await screen.findByRole('region', { name: 'Holdings' }))
    expect(await holdings.findByText('stale')).toBeInTheDocument()
  })

  it('asks for the chosen range', async () => {
    const calls = fakeApi(report())
    renderApp('/')

    await userEvent.click(await screen.findByRole('button', { name: '3M' }))

    const asked = calls.filter((call) => call.path === '/portfolios/7/performance').at(-1)
    expect(asked?.query).toBe(rangeQuery('3M'))
  })

  it('explains each net worth figure on demand', async () => {
    fakeApi(report())
    renderApp('/')
    const worth = within(await screen.findByRole('region', { name: 'Net worth' }))

    const explanations: Array<[string, string]> = [
      [
        'About Net worth',
        'Everything the portfolio holds at the latest close, in its own currency. Cash and savings count; a holding with no price counts as zero.',
      ],
      [
        "About Today's change",
        'How much the net worth moved since the previous close, in money and in percent.',
      ],
      [
        'About TWR, range',
        'Time-weighted return over the selected range. It removes deposits, withdrawals, and units transferred in or out of the portfolio, so it measures how the investments did, not the timing of money.',
      ],
      [
        'About XIRR, range',
        'Money-weighted annual return over the selected range. It counts when money went in and out, including units transferred in or out, so a well-timed deposit lifts it.',
      ],
      [
        'About vs benchmark',
        "The gap in percentage points between the portfolio's TWR and the benchmark's return over the same range.",
      ],
      [
        'About Chart',
        'The portfolio and the benchmark, each indexed to 100 on the first valued day of the range, so their paths compare directly. The dashed line is the benchmark.',
      ],
    ]
    for (const [button, text] of explanations) {
      await userEvent.click(worth.getByRole('button', { name: button }))

      expect(await screen.findByText(text)).toBeInTheDocument()
      await userEvent.keyboard('{Escape}')
    }
  })

  it('shows the failure instead of the figures', async () => {
    fakeApi({
      ...report(),
      'GET /portfolios/7/performance': {
        status: 500,
        body: { error: 'internal', message: 'the report is unavailable' },
      },
    })
    renderApp('/')

    expect(await screen.findByText('the report is unavailable')).toBeInTheDocument()
    expect(screen.queryByRole('region', { name: 'Net worth' })).toBeNull()
    expect(screen.queryByText('Loading…')).toBeNull()
  })

  it("shows today's change without a percent when the start was zero", async () => {
    fakeApi({
      ...report(),
      'GET /portfolios/7/performance': {
        body: { ...PERFORMANCE, day_change_percent: null },
      },
    })
    renderApp('/')

    const worth = within(await screen.findByRole('region', { name: 'Net worth' }))
    expect(
      await worth.findByText(
        new RegExp(`▲ .*${formatMoney(PERFORMANCE.day_change_value ?? '0', 'EUR')} today`),
      ),
    ).toBeInTheDocument()
    expect(worth.queryByText(/—.*today/)).toBeNull()
  })

  it('starts a fresh view when another portfolio is chosen', async () => {
    const cottage = { ...PORTFOLIO, id: 8, name: 'Cottage' }
    const other: Positions = {
      ...POSITIONS,
      total: '250',
      positions: [],
      unpriced_instruments: [],
    }
    const calls = fakeApi({
      ...report(),
      'GET /portfolios': { body: [PORTFOLIO, cottage] },
      'GET /portfolios/8/performance': { body: PERFORMANCE },
      'GET /portfolios/8/positions': { body: other },
      'GET /portfolios/8/accounts': { body: [ACCOUNT] },
    })
    renderApp('/')

    expect(await screen.findByText(formatMoney(POSITIONS.total, 'EUR'))).toBeInTheDocument()
    await userEvent.click(await screen.findByRole('button', { name: '3M' }))
    await userEvent.click(await screen.findByRole('button', { name: /Cottage/ }))

    expect(await screen.findByText(formatMoney(other.total, 'EUR'))).toBeInTheDocument()
    expect(screen.queryByText(formatMoney(POSITIONS.total, 'EUR'))).toBeNull()
    // The range is per view, so the new portfolio starts on the default range.
    const asked = calls.filter((call) => call.path === '/portfolios/8/performance').at(-1)
    expect(asked?.query).toBe(rangeQuery('YTD'))
  })

  it('offers to create a portfolio when there is none', async () => {
    fakeApi({ 'GET /auth/state': signedIn(LAS), 'GET /portfolios': { body: [] } })
    renderApp('/')

    expect(await screen.findByRole('region', { name: 'Create a portfolio' })).toBeInTheDocument()
  })

  it('dates the subtitle with the report day', async () => {
    fakeApi(report())
    renderApp('/')

    expect(
      await screen.findByText(`Household · valued at the ${formatDate(POSITIONS.as_of)} close`),
    ).toBeInTheDocument()
  })

  it('refreshes prices on demand and re-reads the report', async () => {
    const calls = fakeApi({
      ...report(),
      'POST /prices/refresh': { body: { quotes: 3, history: 0, fx: 2, failed: 0 } },
    })
    renderApp('/')

    await userEvent.click(await screen.findByRole('button', { name: 'Refresh prices' }))

    expect(
      await screen.findByText('Prices refreshed: 3 quotes and 2 exchange rates.'),
    ).toBeInTheDocument()
    expect(
      calls.filter((call) => call.method === 'POST' && call.path === '/prices/refresh'),
    ).toHaveLength(1)
    expect(
      calls.filter((call) => call.path === '/portfolios/7/performance').length,
    ).toBeGreaterThan(1)
  })

  it('re-reads the range chosen while a refresh was in flight', async () => {
    let release: () => void = () => {}
    const calls = fakeApi({
      ...report(),
      'POST /prices/refresh': () =>
        new Promise((resolve) => {
          release = () => resolve({ body: { quotes: 1, history: 0, fx: 0, failed: 0 } })
        }),
    })
    renderApp('/')

    await userEvent.click(await screen.findByRole('button', { name: 'Refresh prices' }))
    await userEvent.click(await screen.findByRole('button', { name: '3M' }))
    release()

    await screen.findByText('Prices refreshed: 1 quotes and 0 exchange rates.')
    const asked = calls.filter((call) => call.path === '/portfolios/7/performance').at(-1)
    expect(asked?.query).toBe(rangeQuery('3M'))
  })

  it('shows a failed refresh and keeps the figures', async () => {
    fakeApi({
      ...report(),
      'POST /prices/refresh': {
        status: 500,
        body: { error: 'internal', message: 'the providers are down' },
      },
    })
    renderApp('/')

    await userEvent.click(await screen.findByRole('button', { name: 'Refresh prices' }))

    expect(await screen.findByText('the providers are down')).toBeInTheDocument()
    expect(screen.getByRole('region', { name: 'Net worth' })).toBeInTheDocument()
  })

  it('does not offer the price refresh to a member', async () => {
    fakeApi({ ...report(), 'GET /auth/state': signedIn(BOB) })
    renderApp('/')

    await screen.findByRole('region', { name: 'Net worth' })
    expect(screen.queryByRole('button', { name: 'Refresh prices' })).toBeNull()
  })
})
