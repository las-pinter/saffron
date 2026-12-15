/** The formula API's shapes, and how a metric value reads. */

import type { Grade } from './alerts'
import { accountName, formatMoney, type Account } from './book'

export type FormulaScope = 'portfolio' | 'holding'

export type FormulaFormat = 'number' | 'percent' | 'currency'

/** A formula's alert rule, when it has one. */
export interface FormulaAlert {
  rule_id: number
  enabled: boolean
  grade: Grade
}

/** One value a formula read, or why it has none. */
export interface FormulaValue {
  account_id: number | null
  kind: 'number' | 'boolean' | 'text' | null
  text: string | null
  unavailable: string | null
}

/** A stored formula and the values it reads now. */
export interface Formula {
  id: number
  name: string
  scope: FormulaScope
  expression: string
  description: string
  format: FormulaFormat
  show_as_metric: boolean
  alert: FormulaAlert | null
  values: FormulaValue[]
  created_at: string
  updated_at: string
}

/** What the AI suggests for a request. */
export interface FormulaSuggestion {
  expression: string
  explanation: string
  assumptions: string
}

/** One scope's field and function names. */
export interface FormulaScopeSchema {
  fields: string[]
  functions: string[]
}

/** The reference for both scopes. */
export interface FormulaSchema {
  portfolio: FormulaScopeSchema
  holding: FormulaScopeSchema
}

const TWO_DECIMALS = new Intl.NumberFormat(undefined, {
  minimumFractionDigits: 2,
  maximumFractionDigits: 2,
})

/** A value in its chosen format; an unavailable value says why. */
export function formulaValueText(
  format: FormulaFormat,
  value: FormulaValue | undefined,
  currency: string,
): string {
  if (!value) return '—'
  if (value.unavailable !== null) return value.unavailable
  if (value.text === null) return '—'
  if (value.kind !== 'number') return value.text
  const number = Number(value.text)
  if (!Number.isFinite(number)) return value.text
  switch (format) {
    case 'percent':
      // A formula's percent is already 0 to 100, and a metric carries no sign.
      return `${TWO_DECIMALS.format(number)}%`
    case 'currency':
      return formatMoney(value.text, currency)
    default:
      return TWO_DECIMALS.format(number)
  }
}

/** A formula's values joined for display; each account is named when several report. */
export function formulaValuesText(
  format: FormulaFormat,
  values: FormulaValue[],
  currency: string,
  accounts: Account[] | null,
): string {
  if (values.length === 0) return '—'
  return values
    .map((value) => {
      const text = formulaValueText(format, value, currency)
      return value.account_id === null || values.length === 1
        ? text
        : `${accountName(accounts, value.account_id)}: ${text}`
    })
    .join(' · ')
}
