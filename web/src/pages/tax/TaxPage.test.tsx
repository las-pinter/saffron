import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { formatMoney } from '@/lib/book'
import type { TaxYear } from '@/lib/tax'
import { book, amount } from '@/test/bookFixtures'
import { fakeApi } from '@/test/fakeApi'
import { renderApp } from '@/test/renderApp'

const YEAR = new Date().getFullYear()

/** A figure as the page prints it, whatever direction mark precedes it. */
function money(value: string) {
  return new RegExp(formatMoney(value, 'EUR').replace(/[.*+?^${}()|[\]\\]/g, '\\$&'))
}

const TAX: TaxYear = {
  year: YEAR,
  currency: 'EUR',
  other_capital_income: '0',
  sales: [
    {
      transaction_id: 5,
      instrument_id: 3,
      instrument: 'NOKIA.HE',
      date: `${YEAR}-05-10`,
      gross: '2400.00',
      actual_cost: '1287.00',
      deemed_cost: '480.00',
      gain: '1101.00',
      rule: 'actual',
      applied: '1101.00',
    },
    {
      transaction_id: 6,
      instrument_id: 4,
      instrument: 'FORTUM.HE',
      date: `${YEAR}-07-10`,
      gross: '900.00',
      actual_cost: '180.00',
      deemed_cost: '180.00',
      gain: '720.00',
      rule: 'deemed',
      applied: '0.00',
    },
  ],
  dividends: [
    {
      date: `${YEAR}-06-01`,
      gross: '1000.00',
      taxable: '850.00',
      withheld: '255.00',
      source: 'finnish_listed',
    },
  ],
  ost: [],
  loss_carry_in: '0.00',
  gains: '1101.00',
  losses: '0.00',
  offset: '0.00',
  loss_carry_out: '0.00',
  taxable_income: '1951.00',
  tax: '585.30',
  withheld: '255.00',
  due: '330.30',
  notices: ['The figures cover this portfolio only.'],
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('TaxPage', () => {
  it('shows the year estimate with each rule', async () => {
    const calls = fakeApi({ ...book(), 'GET /portfolios/7/tax': { body: TAX } })
    renderApp('/tax')

    const summary = within(await screen.findByRole('region', { name: 'Summary' }))
    expect(summary.getByText(money('1951.00'))).toBeVisible()
    expect(summary.getByText(money('585.30'))).toBeVisible()
    expect(summary.getByText(money('255.00'))).toBeVisible()
    expect(summary.getByText(money('330.30'))).toBeVisible()

    const sales = within(screen.getByRole('region', { name: 'Sales' }))
    expect(sales.getByText('NOKIA.HE')).toBeVisible()
    // The plain sale counts its whole gain, so both figures show it.
    expect(sales.getAllByText(money('1101.00'))).toHaveLength(2)
    expect(sales.getByText(money('720.00'))).toBeVisible()
    // A gain carries its direction mark, so colour is never the only signal.
    expect(sales.getByRole('cell', { name: money('720.00') }).textContent).toMatch(/^▲/)
    // The small-disposal test excludes the second sale: its gain stays, its counted amount is zero.
    expect(sales.getByText(money('0.00'))).toBeVisible()
    expect(sales.getByText('actual cost')).toBeVisible()

    const dividends = within(screen.getByRole('region', { name: 'Dividends and distributions' }))
    expect(dividends.getByText('Finnish listed')).toBeVisible()

    expect(screen.getByText('The figures cover this portfolio only.')).toBeVisible()
    expect(amount(calls, '/portfolios/7/tax')[0]?.query).toBe(`?year=${YEAR}`)
  })

  it('reads another year on request', async () => {
    const calls = fakeApi({ ...book(), 'GET /portfolios/7/tax': { body: TAX } })
    renderApp('/tax')

    await screen.findByRole('region', { name: 'Summary' })
    await userEvent.click(screen.getByRole('button', { name: 'Next year' }))

    expect(amount(calls, '/portfolios/7/tax').at(-1)?.query).toBe(`?year=${YEAR + 1}`)
  })

  it('sends capital income from outside the book', async () => {
    const calls = fakeApi({ ...book(), 'GET /portfolios/7/tax': { body: TAX } })
    renderApp('/tax')

    await screen.findByRole('region', { name: 'Summary' })
    await userEvent.type(screen.getByLabelText('Other capital income'), '500')

    expect(amount(calls, '/portfolios/7/tax').at(-1)?.query).toBe(
      `?year=${YEAR}&other_capital_income=500`,
    )
  })
})
