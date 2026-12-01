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

/** One instrument as the universe editor lists it. */
export const ALPHA_IN_UNIVERSE = {
  instrument_id: 1,
  name: 'Alpha ETF',
  kind: 'etf',
  isin: 'IE00B4L5Y983',
  currency: 'EUR',
  symbol: 'ALPHA.DE',
  asset_class: 'equity',
  region: 'global',
  fee_percent: '0.2',
  return_6m: '10',
  drawdown: '4',
  as_of: '2026-11-24',
  checked_at: '2026-11-25T06:00:00Z',
}

/** The stubs the universe editor reads, including one addable instrument. */
export function universeStubs() {
  return {
    '/universe': { body: [ALPHA_IN_UNIVERSE] },
    '/instruments/lookup': {
      body: {
        isin: null,
        results: [
          {
            provider: 'yahoo',
            symbol: 'NEW.DE',
            name: 'New Fund',
            kind: 'fund',
            exchange: 'Xetra',
            instrument_id: 9,
          },
        ],
      },
    },
    '/instruments/9': { body: { id: 9, name: 'New Fund', currency: 'EUR', kind: 'fund' } },
    'POST /universe': {
      status: 201,
      body: { ...ALPHA_IN_UNIVERSE, instrument_id: 9, name: 'New Fund', fee_percent: '0.35' },
    },
    'PATCH /universe/1': { body: { ...ALPHA_IN_UNIVERSE, fee_percent: '0.25' } },
  }
}
