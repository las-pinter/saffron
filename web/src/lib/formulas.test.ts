import { describe, expect, it } from 'vitest'
import { formatMoney } from './book'
import { formulaValueText, type FormulaValue } from './formulas'

const VALUE: FormulaValue = { account_id: null, kind: 'number', text: '25', unavailable: null }
const TWO_DECIMALS = new Intl.NumberFormat(undefined, {
  minimumFractionDigits: 2,
  maximumFractionDigits: 2,
})

describe('formulaValueText', () => {
  it('shows a number with two decimals', () => {
    expect(formulaValueText('number', VALUE, 'EUR')).toBe(TWO_DECIMALS.format(25))
  })

  it('shows a percent with two decimals and a sign', () => {
    expect(formulaValueText('percent', VALUE, 'EUR')).toBe(`${TWO_DECIMALS.format(25)}%`)
  })

  it('shows an amount in the portfolio currency', () => {
    expect(formulaValueText('currency', VALUE, 'EUR')).toBe(formatMoney('25', 'EUR'))
  })

  it('shows the reason a value is unavailable', () => {
    const value: FormulaValue = {
      account_id: null,
      kind: null,
      text: null,
      unavailable: 'the price of Nokia is missing',
    }
    expect(formulaValueText('number', value, 'EUR')).toBe('the price of Nokia is missing')
  })

  it('shows a boolean as text', () => {
    const value: FormulaValue = {
      account_id: null,
      kind: 'boolean',
      text: 'true',
      unavailable: null,
    }
    expect(formulaValueText('number', value, 'EUR')).toBe('true')
  })
})
