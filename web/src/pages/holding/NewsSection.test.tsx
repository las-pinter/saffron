import { render, screen } from '@testing-library/react'
import { I18nextProvider } from 'react-i18next'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import { fakeApi } from '@/test/fakeApi'
import { NewsSection } from './NewsSection'

const ITEMS = [
  {
    id: 1,
    source: 'nasdaq',
    source_id: null,
    url: 'https://example.test/order',
    title: 'Nokia wins an order',
    summary: 'The order is large.',
    category: null,
    publisher: null,
    published_at: '2026-11-25T09:00:00Z',
    instruments: [{ id: 3, name: 'Nokia' }],
    analysis: {
      summary: 'The order lifts the outlook.',
      sentiment: 'positive',
      impact: 5,
      confidence: 'high',
      model: 'gpt-4.1',
      created_at: '2026-11-25T10:00:00Z',
    },
  },
  {
    id: 2,
    source: 'google',
    source_id: null,
    url: 'https://example.test/other',
    title: 'A different company',
    summary: null,
    category: null,
    publisher: 'Example Times',
    published_at: '2026-11-25T08:00:00Z',
    instruments: [{ id: 9, name: 'OP-Eurooppa Indeksi B' }],
    analysis: null,
  },
]

function renderSection() {
  render(
    <I18nextProvider i18n={i18n}>
      <NewsSection portfolioId={7} instrumentId={3} />
    </I18nextProvider>,
  )
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('NewsSection', () => {
  it("shows this instrument's news with its reading and hides other instruments' news", async () => {
    const calls = fakeApi({
      'GET /portfolios/7/news': { body: ITEMS.filter((item) => item.instruments[0]?.id === 3) },
    })
    renderSection()

    expect(await screen.findByRole('link', { name: 'Nokia wins an order' })).toHaveAttribute(
      'href',
      'https://example.test/order',
    )
    expect(screen.getByText('The order lifts the outlook.')).toBeInTheDocument()
    expect(screen.getByText('▲ Positive')).toBeInTheDocument()
    expect(screen.getByText('Impact 5/5')).toBeInTheDocument()
    expect(calls[0]?.query).toContain('instrument_id=3')
  })
})
