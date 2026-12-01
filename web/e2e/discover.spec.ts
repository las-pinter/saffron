import { expect, test } from '@playwright/test'
import { expectNoSeriousViolations, signedIn, stubApi } from './support'
import { PORTFOLIO, discoverStubs, universeStubs } from './discoverFixtures'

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

test('an administrator grooms the universe', async ({ page }) => {
  await stubApi(page, { ...signedIn(), ...discoverStubs(), ...universeStubs() })
  await page.goto('/discover')
  await page.getByRole('button', { name: 'Edit universe' }).click()

  const editor = page.getByRole('region', { name: 'Universe' })
  await editor.getByLabel('Fee percent for Alpha ETF').fill('0.25')
  await editor.getByRole('button', { name: 'Save' }).click()
  await expect(editor.getByText('Fee saved.')).toBeVisible()

  await editor.getByLabel('Find an instrument').fill('new')
  await editor.getByRole('button', { name: 'Search' }).click()
  await editor.getByRole('button', { name: /New Fund/ }).click()
  await editor.getByLabel('Fee %').fill('0.35')
  await editor.getByRole('button', { name: 'Add to universe' }).click()
  await expect(editor.getByText('Added to the universe.')).toBeVisible()

  await expectNoSeriousViolations(page)
})

test('a member who is not an administrator sees no editor', async ({ page }) => {
  await stubApi(page, { ...signedIn({ is_admin: false }), ...discoverStubs() })
  await page.goto('/discover')

  await expect(page.getByRole('heading', { name: 'Discover' })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Edit universe' })).toHaveCount(0)
})
