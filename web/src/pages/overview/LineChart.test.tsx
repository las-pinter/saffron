import { fireEvent, render, screen, within } from '@testing-library/react'
import { I18nextProvider } from 'react-i18next'
import { describe, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import { formatMoney } from '@/lib/book'
import { formatDate } from '@/lib/format'
import { LineChart } from './LineChart'

const SERIES = [
  {
    label: 'Portfolio',
    currency: 'EUR',
    area: true,
    points: [
      { date: '2026-01-01', value: 1000 },
      { date: '2026-01-11', value: 1100 },
    ],
  },
  {
    label: 'Benchmark',
    dashed: true,
    points: [
      { date: '2026-01-01', value: 100 },
      { date: '2026-01-11', value: 105 },
    ],
  },
]

function renderChart() {
  render(
    <I18nextProvider i18n={i18n}>
      <LineChart label="Portfolio and benchmark" series={SERIES} />
    </I18nextProvider>,
  )
}

/** jsdom lays nothing out, so the pointer maths needs a plot size. */
function withWidth(element: HTMLElement, width: number) {
  vi.spyOn(element, 'getBoundingClientRect').mockReturnValue({
    x: 0,
    y: 0,
    top: 0,
    left: 0,
    right: width,
    bottom: 224,
    width,
    height: 224,
    toJSON: () => ({}),
  })
}

describe('the line chart', () => {
  it('labels the value axis with round numbers', () => {
    renderChart()

    for (const tick of ['100', '105', '110']) {
      expect(screen.getByText(tick)).toBeInTheDocument()
    }
  })

  it('reads out the values under the pointer, money first and index behind it', () => {
    renderChart()
    const plot = screen.getByTestId('line-chart-plot')
    withWidth(plot, 1000)

    fireEvent.pointerMove(plot, { clientX: 900 })

    const readout = screen.getByTestId('line-chart-readout')
    expect(within(readout).getByText(formatDate('2026-01-11'))).toBeInTheDocument()
    expect(within(readout).getByText(formatMoney('1100', 'EUR'))).toBeInTheDocument()
    expect(within(readout).getByText('index 110')).toBeInTheDocument()
    expect(within(readout).getByText('105')).toBeInTheDocument()
  })

  it('moves the readout from the keyboard', () => {
    renderChart()
    const plot = screen.getByRole('group', { name: 'Portfolio and benchmark' })

    fireEvent.focus(plot)
    expect(
      within(screen.getByTestId('line-chart-readout')).getByText(formatDate('2026-01-11')),
    ).toBeInTheDocument()

    fireEvent.keyDown(plot, { key: 'Home' })
    expect(
      within(screen.getByTestId('line-chart-readout')).getByText(formatDate('2026-01-01')),
    ).toBeInTheDocument()

    fireEvent.keyDown(plot, { key: 'ArrowRight' })
    expect(
      within(screen.getByTestId('line-chart-readout')).getByText(formatDate('2026-01-11')),
    ).toBeInTheDocument()
  })
})
