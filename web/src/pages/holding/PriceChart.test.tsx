import { fireEvent, render, screen, within } from '@testing-library/react'
import { I18nextProvider } from 'react-i18next'
import { describe, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import { formatMoney } from '@/lib/book'
import { formatDate } from '@/lib/format'
import { PriceChart } from './PriceChart'

function renderChart() {
  render(
    <I18nextProvider i18n={i18n}>
      <PriceChart
        points={[
          { date: '2026-01-01', value: 10 },
          { date: '2026-01-11', value: 20 },
        ]}
        averageCost={15}
        buys={[]}
        currency="EUR"
        label="Price from January 1 to January 11"
      />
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
    bottom: 240,
    width,
    height: 240,
    toJSON: () => ({}),
  })
}

describe('the price chart', () => {
  it('labels the value axis with the price range', () => {
    renderChart()

    for (const tick of ['10', '15', '20']) {
      expect(screen.getByText(tick)).toBeInTheDocument()
    }
  })

  it('reads out the price and the average cost under the pointer', () => {
    renderChart()
    const plot = screen.getByTestId('price-chart-plot')
    withWidth(plot, 1000)

    fireEvent.pointerMove(plot, { clientX: 900 })

    const readout = screen.getByTestId('price-chart-readout')
    expect(within(readout).getByText(formatDate('2026-01-11'))).toBeInTheDocument()
    expect(within(readout).getByText(formatMoney('20', 'EUR'))).toBeInTheDocument()
    expect(within(readout).getByText(formatMoney('15', 'EUR'))).toBeInTheDocument()
  })

  it('moves the readout from the keyboard', () => {
    renderChart()
    const plot = screen.getByRole('group', { name: 'Price from January 1 to January 11' })

    fireEvent.focus(plot)
    expect(
      within(screen.getByTestId('price-chart-readout')).getByText(formatDate('2026-01-11')),
    ).toBeInTheDocument()

    fireEvent.keyDown(plot, { key: 'Home' })
    expect(
      within(screen.getByTestId('price-chart-readout')).getByText(formatDate('2026-01-01')),
    ).toBeInTheDocument()
  })
})
