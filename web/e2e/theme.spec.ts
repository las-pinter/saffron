import { expect, test } from '@playwright/test'
import { expectNoSeriousViolations, signedIn, stubApi } from './support'

test('the light theme is chosen from the account menu and kept on a reload', async ({ page }) => {
  await stubApi(page, signedIn())
  await page.goto('/')
  await expect(page.getByRole('navigation', { name: 'Main' })).toBeVisible()

  await page.locator('summary', { hasText: 'Laszlo' }).click()
  const toggle = page.getByRole('switch', { name: 'Light theme' })
  await expect(toggle).toHaveAttribute('aria-checked', 'false')

  await toggle.click()

  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light')
  await expect(toggle).toHaveAttribute('aria-checked', 'true')
  // The tokens, not only the attribute: the parchment ground is on screen.
  await expect
    .poll(() => page.evaluate(() => getComputedStyle(document.body).backgroundColor))
    .toBe('rgb(241, 232, 218)')
  await expectNoSeriousViolations(page)

  await page.reload()

  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light')
  await expect(page.getByRole('navigation', { name: 'Main' })).toBeVisible()
  await expectNoSeriousViolations(page)

  // A second choice returns to saffron night.
  await page.locator('summary', { hasText: 'Laszlo' }).click()
  await page.getByRole('switch', { name: 'Light theme' }).click()

  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
})
