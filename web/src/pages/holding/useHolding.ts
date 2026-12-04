/** One instrument's page: its price, lots, figures, and transactions. */

import { useCallback, useEffect, useRef, useState } from 'react'
import { api } from '@/lib/api'
import type { Account, AccountHoldings, Instrument, Transaction } from '@/lib/book'
import { useErrorMessage } from '@/lib/errors'
import { rangeQuery, type Position, type Positions, type Range } from '@/lib/performance'

export interface HistoryPoint {
  date: string
  close: string
  currency: string
  source: string
}

export interface HoldingData {
  instrument: Instrument | null
  prices: HistoryPoint[] | null
  holdings: AccountHoldings[] | null
  transactions: Transaction[] | null
  positions: Position[]
  /** Currencies the last-day valuation had no rate for. */
  unpricedCurrencies: string[]
  accounts: Account[] | null
  /** The portfolio's currency, which the values are quoted in. */
  baseCurrency: string | null
  error: string | null
  /** Re-reads everything; call it after writing a transaction. */
  reload: () => Promise<void>
}

interface Read {
  instrument: Instrument
  prices: HistoryPoint[]
  holdings: AccountHoldings[]
  transactions: Transaction[]
  positions: Position[]
  unpricedCurrencies: string[]
  accounts: Account[]
  baseCurrency: string
}

async function readHolding(portfolioId: number, instrumentId: number, range: Range): Promise<Read> {
  const base = `/portfolios/${portfolioId}`
  const [instrument, prices, holdings, transactions, state, accounts] = await Promise.all([
    api.get<Instrument>(`/instruments/${instrumentId}`),
    api.get<HistoryPoint[]>(
      `/instruments/${instrumentId}/prices${
        range === 'All' ? '?from=0001-01-01' : rangeQuery(range)
      }`,
    ),
    api.get<AccountHoldings[]>(`${base}/holdings`),
    api.get<Transaction[]>(`${base}/transactions`),
    api.get<Positions>(`${base}/positions`),
    api.get<Account[]>(`${base}/accounts`),
  ])
  return {
    instrument,
    prices,
    holdings,
    transactions,
    positions: state.positions.filter((row) => row.instrument_id === instrumentId),
    unpricedCurrencies: state.unpriced_currencies,
    accounts,
    baseCurrency: state.base_currency,
  }
}

export function useHolding(
  portfolioId: number | null,
  instrumentId: number | null,
  range: Range,
): HoldingData {
  const messageOf = useErrorMessage()
  const [data, setData] = useState<Read | null>(null)
  const [error, setError] = useState<string | null>(null)
  const latest = useRef(0)

  const apply = useCallback((read: Read) => {
    setData(read)
    setError(null)
  }, [])

  const reload = useCallback(async () => {
    if (portfolioId === null || instrumentId === null) return
    const generation = ++latest.current
    try {
      const read = await readHolding(portfolioId, instrumentId, range)
      if (latest.current === generation) apply(read)
    } catch (failure) {
      if (latest.current === generation) setError(messageOf(failure))
    }
  }, [portfolioId, instrumentId, range, apply, messageOf])

  useEffect(() => {
    if (portfolioId === null || instrumentId === null) return
    let live = true
    const generation = ++latest.current
    readHolding(portfolioId, instrumentId, range)
      .then((read) => {
        if (live && latest.current === generation) apply(read)
      })
      .catch((failure: unknown) => {
        if (live && latest.current === generation) setError(messageOf(failure))
      })
    return () => {
      live = false
    }
  }, [portfolioId, instrumentId, range, apply, messageOf])

  return {
    instrument: data?.instrument ?? null,
    prices: data?.prices ?? null,
    holdings: data?.holdings ?? null,
    transactions: data?.transactions ?? null,
    positions: data?.positions ?? [],
    unpricedCurrencies: data?.unpricedCurrencies ?? [],
    accounts: data?.accounts ?? null,
    baseCurrency: data?.baseCurrency ?? null,
    error,
    reload,
  }
}
