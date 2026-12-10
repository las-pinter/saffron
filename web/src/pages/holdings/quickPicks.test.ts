import { describe, expect, it } from 'vitest'
import type { AccountHoldings, Instrument, Transaction } from '@/lib/book'
import { MAX_QUICK_PICKS, quickPicks } from './quickPicks'

function instrument(id: number, name: string): Instrument {
  return {
    id,
    kind: 'stock',
    name,
    isin: null,
    currency: 'EUR',
    asset_class: 'equity',
    region: 'europe',
    stand_in: { symbol: '^STOXX50E', chosen: false },
    created_at: '2026-11-20T09:00:00Z',
    listings: [],
    latest_price: null,
  }
}

function trade(id: number, instrumentId: number, date: string): Transaction {
  return {
    id,
    account_id: 11,
    instrument_id: instrumentId,
    kind: 'buy',
    date,
    quantity: '1',
    price: '10',
    amount: null,
    fee: '0',
    currency: 'EUR',
    fx_rate: null,
    note: null,
  }
}

function held(ids: number[]): AccountHoldings[] {
  return [
    {
      account_id: 11,
      currency: 'EUR',
      cash: '0',
      realized: '0',
      holdings: ids.map((id) => ({
        instrument_id: id,
        quantity: '1',
        cost_basis: '10',
        average_cost: '10',
        lots: [],
      })),
    },
  ]
}

function views(...rows: Instrument[]): Map<number, Instrument> {
  return new Map(rows.map((row) => [row.id, row]))
}

describe('quickPicks', () => {
  it('puts the most recently traded first and then the held instruments', () => {
    const picks = quickPicks(
      [trade(21, 3, '2026-11-21'), trade(20, 4, '2026-11-19')],
      held([3, 5]),
      views(instrument(3, 'Nokia'), instrument(4, 'Nordea'), instrument(5, 'Kone')),
    )

    expect(picks.map((row) => row.id)).toEqual([3, 4, 5])
  })

  it('orders two rows of the same day by the newer row first', () => {
    const picks = quickPicks(
      [trade(31, 4, '2026-11-21'), trade(30, 3, '2026-11-21')],
      null,
      views(instrument(3, 'Nokia'), instrument(4, 'Nordea')),
    )

    expect(picks.map((row) => row.id)).toEqual([4, 3])
  })

  it('skips an instrument whose view is not loaded', () => {
    const picks = quickPicks(
      [trade(21, 99, '2026-11-21')],
      held([98, 3]),
      views(instrument(3, 'Nokia')),
    )

    expect(picks.map((row) => row.id)).toEqual([3])
  })

  it('caps the list and keeps the recents before the held instruments', () => {
    const trades = Array.from({ length: 10 }, (_, index) =>
      trade(100 + index, 30 + index, `2026-11-${String(20 - index).padStart(2, '0')}`),
    )
    const rows = [
      ...trades.map((_, index) => instrument(30 + index, `Recent ${30 + index}`)),
      instrument(50, 'Held'),
    ]

    const picks = quickPicks(trades, held([50]), views(...rows))

    expect(picks).toHaveLength(MAX_QUICK_PICKS)
    expect(picks.map((row) => row.id)).toEqual([30, 31, 32, 33, 34, 35, 36, 37])
  })

  it('is empty without transactions and holdings', () => {
    expect(quickPicks(null, null, views(instrument(3, 'Nokia')))).toEqual([])
  })
})
