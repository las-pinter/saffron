import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { I18nextProvider } from 'react-i18next'
import { describe, expect, it } from 'vitest'
import { i18n } from '@/i18n'
import { formatDate, formatShare } from '@/lib/format'
import type { Review } from '@/lib/review'
import { fakeApi } from '@/test/fakeApi'
import { ReviewSection } from './ReviewSection'

/** The second weekly review: the largest holding turned red, one region moved,
 * one alert fired, and the model wrote a note. */
function review(overrides: Partial<Review> = {}): Review {
  return {
    week: '2026-12-06',
    facts: {
      as_of: '2026-12-06',
      since: '2026-11-29',
      figures: [
        {
          key: 'largest_holding',
          unit: 'percent',
          value: '42',
          level: 'red',
          before_value: '25',
          before_level: 'amber',
        },
        {
          key: 'equity_above_target',
          unit: 'percentage_points',
          value: null,
          level: 'green',
          before_value: null,
          before_level: 'green',
        },
      ],
      exposure: [
        { dimension: 'region', key: 'europe', percent: '80', before_percent: '70' },
        { dimension: 'region', key: 'north_america', percent: '20', before_percent: '20.5' },
        { dimension: 'asset_class', key: 'equity', percent: '60', before_percent: '50' },
        { dimension: 'sector', key: 'energy', percent: '12', before_percent: null },
      ],
      alerts: [{ kind: 'market_fall', grade: 'act', count: 2 }],
    },
    note: 'The largest holding grew past its red line.',
    model: 'mock-model',
    created_at: '2026-12-06T20:30:00Z',
    ...overrides,
  }
}

/** The first review: nothing to compare with and no note. */
function first(): Review {
  return review({
    week: '2026-11-29',
    facts: {
      as_of: '2026-11-29',
      since: null,
      figures: [
        {
          key: 'largest_holding',
          unit: 'percent',
          value: '25',
          level: 'amber',
          before_value: null,
          before_level: null,
        },
      ],
      exposure: [{ dimension: 'region', key: 'europe', percent: '70', before_percent: null }],
      alerts: [],
    },
    note: null,
    model: null,
  })
}

function renderSection(reviews: Review[]) {
  fakeApi({ 'GET /portfolios/7/reviews': { body: reviews } })
  render(
    <I18nextProvider i18n={i18n}>
      <ReviewSection portfolioId={7} />
    </I18nextProvider>,
  )
}

describe('ReviewSection', () => {
  it('shows the newest review with last week, the moved share, the alerts, and the note', async () => {
    renderSection([review(), first()])

    expect(await screen.findByText(`Week ending ${formatDate('2026-12-06')}`)).toBeInTheDocument()
    const figures = within(screen.getByRole('list', { name: 'Risk figures this week' }))
    const holding = figures.getByText('Largest holding').closest('li')
    expect(holding).not.toBeNull()
    expect(within(holding as HTMLElement).getByText(formatShare('42', 4))).toBeInTheDocument()
    expect(within(holding as HTMLElement).getByText('Red')).toBeInTheDocument()
    expect(
      within(holding as HTMLElement).getByText(`last week ${formatShare('25', 4)}, Amber`),
    ).toBeInTheDocument()
    // A share that moved a point or more is named, by its label where it has one;
    // one that moved half a point is not.
    expect(
      screen.getByText(`Region Europe: ${formatShare('80')}, last week ${formatShare('70')}`),
    ).toBeInTheDocument()
    expect(
      screen.getByText(
        `Asset class Equities: ${formatShare('60')}, last week ${formatShare('50')}`,
      ),
    ).toBeInTheDocument()
    expect(
      screen.getByText(`Sector energy: ${formatShare('12')}, last week ${formatShare('0')}`),
    ).toBeInTheDocument()
    expect(screen.queryByText(/North America|north_america/)).not.toBeInTheDocument()
    expect(screen.getByText('2 alerts this week')).toBeInTheDocument()
    expect(screen.getByText('Market fall, act: 2')).toBeInTheDocument()
    expect(screen.getByText('The largest holding grew past its red line.')).toBeInTheDocument()
    expect(
      screen.getByText('Written by mock-model. Speculation, not a forecast.'),
    ).toBeInTheDocument()
  })

  it('lists the earlier reviews in a line each', async () => {
    renderSection([review(), first()])

    await userEvent.click(await screen.findByText('Earlier reviews'))

    expect(
      screen.getByText(`Week ending ${formatDate('2026-11-29')}: 0 red, 1 amber, 0 alerts`),
    ).toBeVisible()
  })

  it('says a first review has nothing to compare and no note', async () => {
    renderSection([first()])

    expect(
      await screen.findByText("This is the first review; next week's compares with it."),
    ).toBeInTheDocument()
    expect(screen.queryByText('Exposure that moved')).not.toBeInTheDocument()
    expect(screen.queryByText(/^last week /)).not.toBeInTheDocument()
    expect(screen.getByText('0 alerts this week')).toBeInTheDocument()
    expect(screen.getByText('No AI note: no provider wrote one this week.')).toBeInTheDocument()
    expect(screen.queryByText('Earlier reviews')).not.toBeInTheDocument()
  })

  it('drops the previous portfolio review when another portfolio is shown', async () => {
    fakeApi({
      'GET /portfolios/7/reviews': { body: [review()] },
      'GET /portfolios/8/reviews': {
        status: 500,
        body: { error: 'internal', message: 'the reviews could not be read' },
      },
    })
    const { rerender } = render(
      <I18nextProvider i18n={i18n}>
        <ReviewSection portfolioId={7} />
      </I18nextProvider>,
    )
    expect(await screen.findByText(`Week ending ${formatDate('2026-12-06')}`)).toBeInTheDocument()

    rerender(
      <I18nextProvider i18n={i18n}>
        <ReviewSection portfolioId={8} />
      </I18nextProvider>,
    )

    expect(screen.queryByText(`Week ending ${formatDate('2026-12-06')}`)).not.toBeInTheDocument()
    expect(await screen.findByRole('alert')).toBeInTheDocument()
    expect(screen.queryByText(`Week ending ${formatDate('2026-12-06')}`)).not.toBeInTheDocument()
  })

  it('says when no review is stored yet', async () => {
    renderSection([])

    expect(
      await screen.findByText(
        'No review yet. Once an administrator turns the weekly review on, one is written each Sunday evening.',
      ),
    ).toBeInTheDocument()
  })
})
