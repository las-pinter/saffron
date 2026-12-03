/** The Finnish tax estimate for one year, as the API serves it. */

import { api } from './api'

export interface TaxSale {
  transaction_id: number
  instrument_id: number
  /** The security's symbol, when the API knows one. */
  instrument: string | null
  date: string
  gross: string
  fee: string
  actual_cost: string
  deemed_cost: string
  gain: string
  rule: 'actual' | 'deemed' | 'mixed'
  applied: string
}

export interface TaxDividend {
  date: string
  gross: string
  taxable: string
  withheld: string
  source: 'finnish_listed' | 'foreign_listed' | 'fund'
}

export interface TaxOst {
  account_id: number
  date: string
  kind: 'deposit' | 'withdrawal' | 'close'
  amount: string
  fair_value: string
  taxable: string
  withheld: string
  loss: string
}

export interface TaxYear {
  year: number
  /** The first year whose rules the estimate applies. */
  rules_year: number
  /** The last year the estimate accepts. */
  last_year: number
  currency: string
  other_capital_income: string
  sales: TaxSale[]
  dividends: TaxDividend[]
  ost: TaxOst[]
  loss_carry_in: string
  gains: string
  losses: string
  offset: string
  loss_carry_out: string
  taxable_income: string
  tax: string
  withheld: string
  due: string
  notices: string[]
}

/** The estimate of `year` for `portfolioId`, with capital income from outside its book. */
export function getTax(
  portfolioId: number,
  year: number,
  otherCapitalIncome?: string,
): Promise<TaxYear> {
  const other = otherCapitalIncome
    ? `&other_capital_income=${encodeURIComponent(otherCapitalIncome)}`
    : ''
  return api.get<TaxYear>(`/portfolios/${portfolioId}/tax?year=${year}${other}`)
}
