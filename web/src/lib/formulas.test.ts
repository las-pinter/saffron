import { describe, expect, it } from 'vitest'
import { formatMoney } from './book'
import { formulaValueText, formulaValuesText, type FormulaValue } from './formulas'
import { ACCOUNT } from '@/test/bookFixtures'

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

  it('says a formula read no values', () => {
    expect(formulaValuesText('number', [], 'EUR', null)).toBe('—')
  })

  it('names each account when several report', () => {
    const second = { ...ACCOUNT, id: 12, name: 'Second book' }
    const values: FormulaValue[] = [
      { account_id: 11, kind: 'number', text: '10', unavailable: null },
      { account_id: 12, kind: 'number', text: '5', unavailable: null },
    ]
    expect(formulaValuesText('number', values, 'EUR', [ACCOUNT, second])).toBe(
      `${ACCOUNT.name}: ${TWO_DECIMALS.format(10)} · ${second.name}: ${TWO_DECIMALS.format(5)}`,
    )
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
