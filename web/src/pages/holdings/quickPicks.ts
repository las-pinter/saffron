import type { AccountHoldings, Instrument, Transaction } from '@/lib/book'
import type { PickedInstrument } from './InstrumentPicker'

/** The most a form offers at once; the search stays for everything else. */
export const MAX_QUICK_PICKS = 8

/**
 * The instruments this portfolio's form offers before the search: the most
 * recently traded first, then the ones it still holds.
 *
 * Both lists are already on the page, so this is a view of loaded data rather
 * than a request. A row whose instrument view is missing is skipped: a chip
 * without a name cannot be shown.
 */
export function quickPicks(
  transactions: Transaction[] | null,
  holdings: AccountHoldings[] | null,
  instruments: Map<number, Instrument>,
): PickedInstrument[] {
  const picked = new Map<number, PickedInstrument>()

  function add(id: number | null) {
    if (id === null || picked.has(id) || picked.size >= MAX_QUICK_PICKS) return
    const view = instruments.get(id)
    if (view !== undefined) {
      picked.set(id, { id: view.id, name: view.name, currency: view.currency })
    }
  }

  // Same-day rows fall back to the newer row; the API assigns the higher id.
  const recent = [...(transactions ?? [])].sort(
    (a, b) => b.date.localeCompare(a.date) || b.id - a.id,
  )
  for (const row of recent) add(row.instrument_id)

  for (const state of holdings ?? []) {
    for (const holding of state.holdings) add(holding.instrument_id)
  }

  return [...picked.values()]
}
