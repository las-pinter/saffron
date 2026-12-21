import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { formatMoney } from '@/lib/book'
import { formatDate, formatPercent, formatPointGap, formatPoints, formatShare } from '@/lib/format'
import { rangeQuery, type Positions } from '@/lib/performance'
import { ACCOUNT, NOKIA, PORTFOLIO } from '@/test/bookFixtures'
import { fakeApi } from '@/test/fakeApi'
import { LAS, BOB, signedIn } from '@/test/fixtures'
import { renderApp } from '@/test/renderApp'
import { PERFORMANCE, POSITIONS, RISK, report } from '@/test/reportFixtures'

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
    const worth = within(await screen.findByRole('region', { name: 'Portfolio value' }))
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

  it('shows the risk figures with their colours and notes', async () => {
    fakeApi(report())
    renderApp('/')

    const risk = within(await screen.findByRole('region', { name: 'Risk' }))
    expect(await risk.findByText('Largest holding')).toBeInTheDocument()
    expect(risk.getByText(formatShare('50'))).toBeInTheDocument()
    // Every figure carries a colour word, so the colour is never the only signal.
    expect(risk.getByText('Red')).toBeInTheDocument()
    expect(risk.getAllByText('Amber')).toHaveLength(4)
    expect(risk.getAllByText('Green')).toHaveLength(2)
    // A percentage-point figure says so.
    expect(risk.getByText(formatPointGap('3'))).toBeInTheDocument()
    // Each figure has its own note, and an own line says so.
    const custom = risk.getByRole('button', { name: 'About Fall from a peak, five years' })
    await userEvent.click(custom)
    const note = within(risk.getByRole('note'))
    expect(note.getByText(/largest fall from a peak/)).toBeInTheDocument()
    expect(note.getByText('Amber from 10%, red from 20%.')).toBeInTheDocument()
    expect(note.getByText("These are this portfolio's own lines.")).toBeInTheDocument()
  })

  it('explains every figure and the lines it uses', async () => {
    fakeApi(report())
    renderApp('/')

    const risk = within(await screen.findByRole('region', { name: 'Risk' }))
    await risk.findByText('Largest holding')
    // Every note says what its figure measures; the name alone would mean a
    // missing translation, since the note falls back to the name.
    const notes: [string, string][] = [
      ['Largest holding', 'The largest share one instrument holds'],
      ['Largest region', "The largest named region's share"],
      ['Largest sector', "The largest sector's share"],
      ['Outside the base currency', 'The weight in currencies other than the portfolio'],
      ['Equity above target', 'How far the equity share sits above its target'],
      ['One-year volatility', "The last year's volatility of the portfolio's value"],
      ['Fall from a peak, five years', 'The largest fall from a peak in the last five years'],
    ]
    for (const [figure, about] of notes) {
      await userEvent.click(risk.getByRole('button', { name: `About ${figure}` }))
      const note = within(risk.getByRole('note'))
      expect(note.getByText(about, { exact: false })).toBeInTheDocument()
      expect(note.getByText(/^Amber from .*, red from .*\.$/)).toBeInTheDocument()
    }
    // A percentage-point figure's lines are magnitudes, not changes.
    await userEvent.click(risk.getByRole('button', { name: 'About Equity above target' }))
    const note = within(risk.getByRole('note'))
    expect(note.getByText('Amber from 5 pp, red from 10 pp.')).toBeInTheDocument()
    expect(note.getByText('These are the default lines.')).toBeInTheDocument()
  })

  it('shows a value at the precision the colour is decided at', async () => {
    const figures = RISK.figures.map((figure) =>
      figure.key === 'largest_holding' ? { ...figure, value: '19.996', level: 'green' } : figure,
    )
    fakeApi({ ...report(), 'GET /portfolios/7/risk': { body: { ...RISK, figures } } })
    renderApp('/')

    const risk = within(await screen.findByRole('region', { name: 'Risk' }))
    const row = (await risk.findByText('Largest holding')).closest('li')
    // Below the 20% amber line, so green; the row shows the figure that was
    // judged rather than rounding it up onto the line.
    expect(within(row as HTMLElement).getByText('19.996%')).toBeInTheDocument()
    expect(within(row as HTMLElement).getByText('Green')).toBeInTheDocument()
  })

  it('shows a dash for a figure with nothing to measure', async () => {
    const figures = RISK.figures.map((figure) =>
      figure.key === 'largest_sector' ? { ...figure, value: null, level: 'green' } : figure,
    )
    fakeApi({ ...report(), 'GET /portfolios/7/risk': { body: { ...RISK, figures } } })
    renderApp('/')

    const risk = within(await screen.findByRole('region', { name: 'Risk' }))
    const row = (await risk.findByText('Largest sector')).closest('li')
    expect(within(row as HTMLElement).getByText('—')).toBeInTheDocument()
    // The colour word still reads, and the note says why there is no value.
    expect(within(row as HTMLElement).getByText('Green')).toBeInTheDocument()
    await userEvent.click(risk.getByRole('button', { name: 'About Largest sector' }))
    expect(
      within(risk.getByRole('note')).getByText('There is nothing to measure yet.'),
    ).toBeInTheDocument()
  })

  it('places the risk card after the exposure map', async () => {
    fakeApi(report())
    renderApp('/')

    const exposure = await screen.findByRole('region', { name: 'Exposure' })
    const risk = await screen.findByRole('region', { name: 'Risk' })
    expect(exposure.compareDocumentPosition(risk)).toBe(Node.DOCUMENT_POSITION_FOLLOWING)
  })

  it('shows a failed risk read as an error', async () => {
    fakeApi({
      ...report(),
      'GET /portfolios/7/risk': {
        status: 500,
        body: { error: 'internal', message: 'the figures could not be read' },
      },
    })
    renderApp('/')

    const risk = within(await screen.findByRole('region', { name: 'Risk' }))
    expect(await risk.findByText('the figures could not be read')).toBeInTheDocument()
    expect(risk.queryByText('No figures to show yet.')).toBeNull()
  })

  it('shows what the three crises would have cost', async () => {
    fakeApi(report())
    renderApp('/')

    const stress = within(await screen.findByRole('region', { name: 'Stress tests' }))
    expect(await stress.findByText(/Financial crisis, 2008/)).toBeInTheDocument()
    // Each replay gives its change in the base currency and as a percent.
    expect(stress.getByText(formatMoney('-700', 'EUR'))).toBeInTheDocument()
    expect(stress.getByText(formatPercent('-35'))).toBeInTheDocument()
    expect(stress.getByText(formatMoney('-150', 'EUR'))).toBeInTheDocument()
    // The figures that rest on an index say so, and so does a holding nothing
    // could measure.
    expect(
      stress.getByText(/Based on an index, not the holding: Nokia \(\^GSPC\)/),
    ).toBeInTheDocument()
    expect(stress.getByText(/No history to measure: Deep Fund/)).toBeInTheDocument()
  })

  it('tries a custom shock and shows what it would move', async () => {
    const shock = {
      kind: 'region',
      key: 'europe',
      shock: '-20',
      value: '2000',
      exposed: '1000',
      exposed_percent: '50',
      change: '-200',
      percent: '-10',
      known: true,
    }
    const calls = fakeApi({
      ...report(),
      'POST /portfolios/7/stress/shock': { body: shock },
    })
    renderApp('/')

    const stress = within(await screen.findByRole('region', { name: 'Stress tests' }))
    await stress.findByText(/Financial crisis, 2008/)
    await userEvent.type(screen.getByLabelText('Bucket'), 'europe')
    await userEvent.click(stress.getByRole('button', { name: 'Try it' }))

    expect(
      await stress.findByText(
        `europe at ${formatPercent('-20')}: ${formatMoney('1000', 'EUR')} (${formatPercent('50')} of the portfolio) would move ${formatMoney('-200', 'EUR')} (${formatPercent('-10')}).`,
      ),
    ).toBeInTheDocument()
    const sent = calls.find((call) => call.path === '/portfolios/7/stress/shock')
    expect(sent?.method).toBe('POST')
    expect(sent?.body).toEqual({ kind: 'region', key: 'europe', shock: '-20' })
  })

  it('names a bucket the exposure map does not hold', async () => {
    fakeApi({
      ...report(),
      'POST /portfolios/7/stress/shock': {
        body: {
          kind: 'sector',
          key: 'energy',
          shock: '-20',
          value: '2000',
          exposed: '0',
          exposed_percent: '0',
          change: '0',
          percent: '0',
          known: false,
        },
      },
    })
    renderApp('/')

    const stress = within(await screen.findByRole('region', { name: 'Stress tests' }))
    await stress.findByText(/Financial crisis, 2008/)
    await userEvent.type(screen.getByLabelText('Bucket'), 'energy')
    await userEvent.click(stress.getByRole('button', { name: 'Try it' }))

    // A key the map does not hold is not the same as a bucket of nothing.
    expect(await stress.findByText(/That bucket is not in the exposure map/)).toBeInTheDocument()
  })

  it('shows a failed shock read as an error', async () => {
    fakeApi({
      ...report(),
      'POST /portfolios/7/stress/shock': {
        status: 400,
        body: { error: 'invalid_shock', message: 'the shock is between -100 and 100 percent' },
      },
    })
    renderApp('/')

    const stress = within(await screen.findByRole('region', { name: 'Stress tests' }))
    await stress.findByText(/Financial crisis, 2008/)
    await userEvent.click(stress.getByRole('button', { name: 'Try it' }))

    expect(await stress.findByText('the shock is between -100 and 100 percent')).toBeInTheDocument()
  })

  it('keeps the shock form from a viewer', async () => {
    fakeApi({
      ...report(),
      'GET /portfolios': { body: [{ ...PORTFOLIO, role: 'viewer' }] },
    })
    renderApp('/')

    const stress = within(await screen.findByRole('region', { name: 'Stress tests' }))
    await stress.findByText(/Financial crisis, 2008/)
    expect(stress.queryByRole('button', { name: 'Try it' })).toBeNull()
    // The replays are still there for a viewer to read.
    expect(stress.getByText(formatMoney('-700', 'EUR'))).toBeInTheDocument()
  })

  it('warns when the counted cash behind the portfolio value is overdrawn', async () => {
    const positions = { ...POSITIONS, total: '-50', cash_value: '-650' }
    fakeApi({ ...report(), 'GET /portfolios/7/positions': { body: positions } })
    renderApp('/')

    const worth = within(await screen.findByRole('region', { name: 'Portfolio value' }))
    expect(
      await worth.findByText(
        `Holdings ${formatMoney('600', 'EUR')} · Cash ${formatMoney('-650', 'EUR')}`,
      ),
    ).toBeInTheDocument()
    expect(
      worth.getByText(
        'Counted cash is overdrawn. Record the deposits that funded these purchases, or stop counting the cash of that account on the Holdings page.',
      ),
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
    const worth = within(screen.getByRole('region', { name: 'Portfolio value' }))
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
        text: "The holding's share of the portfolio value. When counted cash is overdrawn, so the value is smaller than the holdings' value, its share of the holdings' value instead.",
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

  it('keeps one of each section after the range changes', async () => {
    fakeApi(report())
    renderApp('/')
    const sections = ['Exposure', 'Risk', 'Weekly review', 'Stress tests']
    for (const name of sections) {
      expect(await screen.findByRole('region', { name })).toBeInTheDocument()
    }

    for (const range of ['3M', '1Y', 'YTD']) {
      await userEvent.click(screen.getByRole('button', { name: range }))
      await screen.findByRole('region', { name: 'Portfolio value' })
    }

    for (const name of sections) {
      expect(await screen.findAllByRole('region', { name })).toHaveLength(1)
    }
  })

  it('explains each portfolio value figure on demand', async () => {
    fakeApi(report())
    renderApp('/')
    const worth = within(await screen.findByRole('region', { name: 'Portfolio value' }))

    const explanations: Array<[string, string]> = [
      [
        'About Portfolio value',
        "What the holdings are worth at the latest close, in the portfolio's currency. Savings and cash accounts count, and so does the cash of an account set to count it; a holding with no price counts as zero.",
      ],
      [
        "About Today's change",
        'How much the portfolio value moved since the previous close, in money and in percent.',
      ],
      [
        'About TWR, range',
        "Time-weighted return over the selected range. It removes money put in and taken out, so it measures how the investments did, not the timing of money. Money moves by deposit and withdrawal where an account's cash counts, by buy and sale where it does not, and by units transferred in or out.",
      ],
      [
        'About XIRR, range',
        "Money-weighted annual return over the selected range. It counts when money went in and out: deposits and withdrawals where an account's cash counts, buys and sales where it does not, and units transferred in or out. A well-timed buy lifts it.",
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
    expect(screen.queryByRole('region', { name: 'Portfolio value' })).toBeNull()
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

    const worth = within(await screen.findByRole('region', { name: 'Portfolio value' }))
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

  it('names the instruments a refresh could not price', async () => {
    fakeApi({
      ...report(),
      'POST /prices/refresh': {
        body: { quotes: 3, history: 0, fx: 2, failed: 2, failed_names: ['Fund A', 'Fund B'] },
      },
    })
    renderApp('/')

    await userEvent.click(await screen.findByRole('button', { name: 'Refresh prices' }))

    expect(
      await screen.findByText('Prices refreshed, but 2 could not be fetched: Fund A, Fund B.'),
    ).toBeInTheDocument()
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
    expect(screen.getByRole('region', { name: 'Portfolio value' })).toBeInTheDocument()
  })

  it('does not offer the price refresh to a member', async () => {
    fakeApi({ ...report(), 'GET /auth/state': signedIn(BOB) })
    renderApp('/')

    await screen.findByRole('region', { name: 'Portfolio value' })
    expect(screen.queryByRole('button', { name: 'Refresh prices' })).toBeNull()
  })
})
