import { expect, test } from '@playwright/test'
import { expectNoSeriousViolations, signedIn, stubApi } from './support'
import { PORTFOLIO, discoverStubs } from './discoverFixtures'

test('the chips and the detail panel work', async ({ page }) => {
  await stubApi(page, { ...signedIn(), ...discoverStubs() })
  await page.goto('/discover')

  await expect(page.getByRole('heading', { name: 'Discover' })).toBeVisible()
  await expect(page.getByText('Cheap and broad.')).toBeVisible()

  await page.getByRole('button', { name: 'Stocks 1' }).click()
  await expect(page.getByRole('button', { name: 'Beta Oyj' })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Alpha ETF' })).toHaveCount(0)

  await page.getByRole('button', { name: 'All 2' }).click()
  await page.getByRole('button', { name: 'Beta Oyj' }).click()
  await expect(page.getByRole('heading', { name: 'Beta Oyj', level: 2 })).toBeVisible()
  await expect(page.getByText(/did not cover this candidate/)).toBeVisible()

  await page.getByRole('button', { name: 'Alpha ETF' }).click()
  await expect(page.getByRole('heading', { name: 'Alpha ETF', level: 2 })).toBeVisible()
  await expect(page.getByText('Cheap and broad.')).toBeVisible()
  await page.getByRole('button', { name: 'Add to watchlist' }).click()
  // The button is dimmed while the write runs; the axe pass waits for it to settle.
  await expect(page.getByRole('button', { name: 'Add to watchlist' })).toBeEnabled()

  await expectNoSeriousViolations(page)
})

test('a portfolio without a scan says so', async ({ page }) => {
  await stubApi(page, {
    ...signedIn(),
    '/portfolios': { body: [PORTFOLIO] },
    '/portfolios/9/discover': {
      body: { scanned_day: null, allocation: [], candidates: [], reviewed_day: null },
    },
  })
  await page.goto('/discover')

  await expect(page.getByText('The scan has not run yet')).toBeVisible()
  await expect(
    page.getByText('The universe is empty, so there is nothing to rank yet.'),
  ).toBeVisible()
})
