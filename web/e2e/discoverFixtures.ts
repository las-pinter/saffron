/** The discover page's stubs, shared by its specs. */

/** A portfolio with a scanned universe. */
export const PORTFOLIO = {
  id: 9,
  name: 'Household',
  base_currency: 'EUR',
  benchmark_instrument_id: null,
  role: 'owner',
  owner: { id: 1, username: 'las', display_name: 'Laszlo' },
  created_at: '2026-11-20T09:00:00Z',
  archived_at: null,
}

const CANDIDATE = {
  isin: null,
  currency: 'EUR',
  asset_class: 'equity',
  region: 'global',
  as_of: '2026-11-24',
  checked_at: '2026-11-25T06:00:00Z',
}

/** Two candidates, the first with the day's note. */
export const DISCOVER = {
  scanned_day: '2026-11-25',
  allocation: [],
  reviewed_day: '2026-11-25',
  candidates: [
    {
      ...CANDIDATE,
      instrument_id: 1,
      name: 'Alpha ETF',
      kind: 'etf',
      symbol: 'ALPHA.DE',
      fee_percent: '0.2',
      return_6m: '10',
      drawdown: '4',
      fit_percent: '85',
      watched: false,
      note: 'Cheap and broad.',
    },
    {
      ...CANDIDATE,
      instrument_id: 2,
      name: 'Beta Oyj',
      kind: 'stock',
      symbol: 'BETA.HE',
      fee_percent: null,
      return_6m: '5',
      drawdown: '10',
      fit_percent: '40',
      watched: false,
      note: null,
    },
  ],
}

/** The stubs the populated discover page reads. */
export function discoverStubs() {
  return {
    '/portfolios': { body: [PORTFOLIO] },
    '/portfolios/9/discover': { body: DISCOVER },
    'POST /portfolios/9/discover/watchlist': { status: 201 },
  }
}
