/** What selling a number of units would cost, as the API serves it. */

import { api } from './api'

/** One lot a simulated sale would consume. */
export interface SoldLot {
  acquired: string
  quantity: string
  /** What one unit cost, fees included. */
  unit_cost: string
}

/** The tax and fees a sale would add, every figure in euro. */
export interface SellCost {
  currency: string
  /** The day the sale is priced for. */
  day: string
  quantity: string
  /** One unit before the fee. */
  price: string
  fee: string
  gross: string
  actual_cost: string
  deemed_cost: string
  /** The gain under the better deduction; negative for a loss. */
  gain: string
  /** `actual`, `deemed`, or `mixed`. */
  rule: string
  /** The tax the sale adds to the year; negative when it lowers it. */
  tax: string
  room_before: string
  room_after: string
  /** Whether the small-disposal tests leave the sale out of the year. */
  excluded: boolean
  lots: SoldLot[]
}

/** The sale to price: its account and its amounts in that account's currency. */
export interface SellCostRequest {
  accountId: number
  quantity: string
  price: string
  fee?: string
}

/** What selling `sale` on the run day would cost. */
export function readSellCost(
  portfolioId: number,
  instrumentId: number,
  sale: SellCostRequest,
): Promise<SellCost> {
  const query = new URLSearchParams({
    account_id: String(sale.accountId),
    quantity: sale.quantity,
    price: sale.price,
  })
  if (sale.fee !== undefined && sale.fee.trim() !== '') query.set('fee', sale.fee)
  return api.get<SellCost>(
    `/portfolios/${portfolioId.toString()}/instruments/${instrumentId.toString()}/sell-cost?${query.toString()}`,
  )
}
