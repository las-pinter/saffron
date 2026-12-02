import { expect, test } from '@playwright/test'
import { expectNoSeriousViolations, signedIn, stubApi } from './support'

const SIGNED_IN_PAGES = [
  { path: '/', heading: 'Overview' },
  { path: '/holdings', heading: 'Holdings' },
  { path: '/discover', heading: 'Create a portfolio' },
  { path: '/ai', heading: 'Create a portfolio' },
  { path: '/settings', heading: 'Settings' },
]

for (const theme of ['dark', 'light'] as const) {
  for (const { path, heading } of SIGNED_IN_PAGES) {
    test(`${path} has no serious accessibility violations in the ${theme} theme`, async ({
      page,
    }) => {
      if (theme === 'light') {
        await page.addInitScript(() => window.localStorage.setItem('saffron.theme', 'light'))
      }
      await stubApi(page, signedIn())
      await page.goto(path)
      await expect(page.getByRole('navigation', { name: 'Main' })).toBeVisible()
      await expect(page.getByRole('heading', { name: heading }).first()).toBeVisible()
      await expect(page.locator('html')).toHaveAttribute('data-theme', theme)
      if (path === '/settings') {
        await expect(page.getByText('No passkeys yet.')).toBeVisible()
        await expect(page.getByLabel('Use FT markets for fund prices')).toBeVisible()
      }

      await expectNoSeriousViolations(page)
    })
  }
}

for (const theme of ['dark', 'light'] as const) {
  test(`the sign-in screen has no serious accessibility violations in the ${theme} theme`, async ({
    page,
  }) => {
    if (theme === 'light') {
      await page.addInitScript(() => window.localStorage.setItem('saffron.theme', 'light'))
    }
    await stubApi(page, { '/auth/state': { body: { setup_required: false, user: null } } })
    await page.goto('/login')
    await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible()
    await expect(page.locator('html')).toHaveAttribute('data-theme', theme)

    await expectNoSeriousViolations(page)
  })

  test(`the setup screen has no serious accessibility violations in the ${theme} theme`, async ({
    page,
  }) => {
    if (theme === 'light') {
      await page.addInitScript(() => window.localStorage.setItem('saffron.theme', 'light'))
    }
    await stubApi(page, { '/auth/state': { body: { setup_required: true, user: null } } })
    await page.goto('/setup')
    await expect(page.getByRole('heading', { name: 'Set up Saffron' })).toBeVisible()
    await expect(page.locator('html')).toHaveAttribute('data-theme', theme)

    await expectNoSeriousViolations(page)
  })
}
