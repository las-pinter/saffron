import { expect, test } from '@playwright/test'
import { formatMoney } from '../src/lib/book'
import { expectNoSeriousViolations, signedIn, stubApi } from './support'
import { PORTFOLIO, TAX } from './taxFixtures'

/** A figure as the page prints it, whatever direction mark precedes it. */
function money(value: string) {
  return new RegExp(formatMoney(value, 'EUR').replace(/[.*+?^${}()|[\]\\]/g, '\\$&'))
}

test('the tax page shows the year estimate with its rules', async ({ page }) => {
  await stubApi(page, {
    ...signedIn(),
    '/portfolios': { body: [PORTFOLIO] },
    '/portfolios/9/tax': { body: TAX },
  })
  await page.goto('/tax')

  await expect(page.getByRole('heading', { name: 'Tax estimate' })).toBeVisible()
  const summary = page.getByRole('region', { name: 'Summary' })
  await expect(summary.getByText(money('1951.00'))).toBeVisible()
  await expect(summary.getByText(money('585.30'))).toBeVisible()
  await expect(summary.getByText(money('330.30'))).toBeVisible()

  const sales = page.getByRole('region', { name: 'Sales', exact: true })
  await expect(sales.getByText('NOKIA.HE')).toBeVisible()
  // The plain sale counts its whole gain, so both figures show it.
  await expect(sales.getByText(money('1101.00'))).toHaveCount(2)
  // The second sale keeps its gain while the small-disposal test counts zero.
  await expect(sales.getByText(money('720.00'))).toBeVisible()
  await expect(sales.getByText(money('0.00'))).toBeVisible()
  await expect(sales.getByRole('cell', { name: 'actual cost' })).toBeVisible()

  const ost = page.getByRole('region', { name: 'Equity savings account', exact: true })
  await expect(ost.getByRole('cell', { name: 'Withdrawal' })).toBeVisible()

  const dividends = page.getByRole('region', { name: 'Dividends and distributions', exact: true })
  await expect(dividends.getByRole('cell', { name: 'Finnish listed' })).toBeVisible()

  await expect(page.getByText('The figures cover this portfolio only.')).toBeVisible()
  await expectNoSeriousViolations(page)
})

test('the tax page sends capital income from outside the book', async ({ page }) => {
  const queries: string[] = []
  page.on('request', (request) => {
    const url = new URL(request.url())
    if (url.pathname === '/api/portfolios/9/tax') queries.push(url.search)
  })
  await stubApi(page, {
    ...signedIn(),
    '/portfolios': { body: [PORTFOLIO] },
    '/portfolios/9/tax': { body: TAX },
  })
  await page.goto('/tax')

  await page.getByLabel('Other capital income').fill('5000')
  await page.getByLabel('Other capital income').press('Enter')
  await expect.poll(() => queries.at(-1)).toBe(`?year=${TAX.year}&other_capital_income=5000`)
})
