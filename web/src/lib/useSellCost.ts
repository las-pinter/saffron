import { useEffect, useState } from 'react'
import { useErrorMessage } from './errors'
import { readSellCost, type SellCost } from './sellCost'

/** How long the amounts rest before the engine is asked. */
const DEBOUNCE_MS = 400

/** One sale to price, with the portfolio and instrument it belongs to. */
export interface SaleInputs {
  portfolioId: number
  instrumentId: number
  accountId: number
  quantity: string
  price: string
  fee: string
  /** Whether the caller withholds pricing for now, such as a row in another currency. */
  blocked?: boolean
}

/** The engine's answer for the sale in hand. */
export interface SaleCostResult {
  /** Whether the amounts are complete enough to price. */
  ready: boolean
  cost: SellCost | null
  error: string | null
}

/** Whether `text` is a plain non-negative decimal the API's parser takes. */
function isDecimal(text: string): boolean {
  return /^\d+(\.\d+)?$/.test(text.trim())
}

/**
 * Prices the sale in hand through the sell-cost route, after the amounts rest.
 * The answer is keyed by the path and the amounts that asked for it, so a
 * changed input never shows an older answer.
 */
export function useSellCost(sale: SaleInputs): SaleCostResult {
  const messageOf = useErrorMessage()
  const { portfolioId, instrumentId, accountId, quantity, price, fee, blocked = false } = sale
  const key = `${String(portfolioId)}|${String(instrumentId)}|${String(accountId)}|${quantity.trim()}|${price.trim()}|${fee.trim()}`
  const [shown, setShown] = useState<{ key: string; cost: SellCost } | null>(null)
  const [failed, setFailed] = useState<{ key: string; message: string } | null>(null)
  const ready =
    !blocked &&
    accountId !== 0 &&
    isDecimal(quantity) &&
    Number(quantity) > 0 &&
    isDecimal(price) &&
    (fee.trim() === '' || isDecimal(fee))

  useEffect(() => {
    if (!ready) return
    let live = true
    const timer = setTimeout(() => {
      readSellCost(portfolioId, instrumentId, {
        accountId,
        quantity: quantity.trim(),
        price: price.trim(),
        fee: fee.trim(),
      })
        .then((next) => {
          if (!live) return
          setShown({ key, cost: next })
          setFailed(null)
        })
        .catch((failure: unknown) => {
          if (!live) return
          setShown(null)
          setFailed({ key, message: messageOf(failure) })
        })
    }, DEBOUNCE_MS)
    return () => {
      live = false
      clearTimeout(timer)
    }
  }, [ready, key, portfolioId, instrumentId, accountId, quantity, price, fee, messageOf])

  return {
    ready,
    cost: ready && shown?.key === key ? shown.cost : null,
    error: ready && failed?.key === key ? failed.message : null,
  }
}
