import { expect, test } from '@playwright/test'
import {
  EMPTY_EXPOSURE,
  NO_RISK,
  NO_STRESS,
  expectNoHorizontalScroll,
  expectNoSeriousViolations,
  signedIn,
  stubApi,
} from './support'
import { ALPHA_IN_UNIVERSE, discoverStubs, universeStubs } from './discoverFixtures'
import { PORTFOLIO, TAX } from './taxFixtures'

// 390 × 844 is the phone the design guide names.
test.use({ viewport: { width: 390, height: 844 } })

const SIGNED_IN_PAGES = ['/', '/holdings', '/tax', '/discover', '/ai', '/settings'] as const

for (const path of SIGNED_IN_PAGES) {
  test(`${path} does not scroll sideways at 390 px`, async ({ page }) => {
    await stubApi(page, signedIn())
    await page.goto(path)
    await expect(page.getByRole('navigation', { name: 'Sections' })).toBeVisible()
    if (path === '/settings') {
      await expect(page.getByText('No passkeys yet.')).toBeVisible()
      await expect(page.getByLabel('Use FT markets for fund prices and breakdowns')).toBeVisible()
    }

    await expectNoHorizontalScroll(page)
  })
}

test('the portfolio menu does not scroll sideways at 390 px', async ({ page }) => {
  await stubApi(page, {
    ...signedIn(),
    '/portfolios': {
      body: [
        {
          id: 9,
          name: 'Household',
          base_currency: 'EUR',
          benchmark_instrument_id: null,
          role: 'owner',
          owner: { id: 1, username: 'las', display_name: 'Laszlo' },
          created_at: '2026-11-20T09:00:00Z',
          archived_at: null,
        },
      ],
    },
    '/portfolios/9/accounts': { body: [] },
    '/portfolios/9/transactions': { body: [] },
    '/portfolios/9/holdings': { body: [] },
  })
  await page.goto('/holdings')
  await page.locator('summary', { hasText: 'Household' }).click()
  await expect(page.getByRole('button', { name: /Household/ })).toBeVisible()

  await expectNoHorizontalScroll(page)
})

test('the populated tax page does not scroll sideways at 390 px', async ({ page }) => {
  await stubApi(page, {
    ...signedIn(),
    '/portfolios': { body: [PORTFOLIO] },
    '/portfolios/9/tax': { body: TAX },
  })
  await page.goto('/tax')
  await expect(page.getByRole('region', { name: 'Sales', exact: true })).toBeVisible()

  await expectNoHorizontalScroll(page)
})

test('the sign-in screen does not scroll sideways at 390 px', async ({ page }) => {
  await stubApi(page, { '/auth/state': { body: { setup_required: false, user: null } } })
  await page.goto('/login')
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible()

  await expectNoHorizontalScroll(page)
  await expectNoSeriousViolations(page)
})

test('the setup screen does not scroll sideways at 390 px', async ({ page }) => {
  await stubApi(page, { '/auth/state': { body: { setup_required: true, user: null } } })
  await page.goto('/setup')
  await expect(page.getByRole('heading', { name: 'Set up Saffron' })).toBeVisible()

  await expectNoHorizontalScroll(page)
})

test('the two-factor setup step does not scroll sideways at 390 px', async ({ page }) => {
  await stubApi(page, {
    ...signedIn(),
    '/auth/totp/setup': {
      body: {
        secret: 'JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP',
        otpauth_url: 'otpauth://totp/Saffron:las?secret=JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP',
      },
    },
  })
  await page.goto('/settings')
  const section = page.getByRole('region', { name: 'Two-factor sign-in' })
  await section.getByLabel('Password').fill('correct horse battery')
  await section.getByRole('button', { name: 'Set up two-factor sign-in' }).click()
  await expect(section.getByText('JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP')).toBeVisible()

  await expectNoHorizontalScroll(page)
  await expectNoSeriousViolations(page)
})

test('the populated AI desk does not scroll sideways at 390 px', async ({ page }) => {
  const call = {
    id: 1,
    instrument_id: 3,
    instrument_name: 'Nokia',
    direction: 'buy',
    confidence: 'high',
    reasons: ['The order book is full.'],
    invalidation: 'A close below the average cost.',
    data_used: [],
    price: '60',
    price_date: '2026-11-27',
    currency: 'EUR',
    benchmark_name: 'iShares Core MSCI World',
    called_at: '2026-11-26T10:00:00Z',
    model: 'claude-sonnet-5-5',
    scores: [],
  }
  await stubApi(page, {
    ...signedIn(),
    '/portfolios': {
      body: [
        {
          id: 9,
          name: 'Household',
          base_currency: 'EUR',
          benchmark_instrument_id: null,
          role: 'owner',
          owner: { id: 1, username: 'las', display_name: 'Laszlo' },
          created_at: '2026-11-20T09:00:00Z',
          archived_at: null,
        },
      ],
    },
    '/portfolios/9/digest': {
      body: {
        day: '2026-11-27',
        text: 'A calm morning.',
        model: 'claude-sonnet-5-5',
        created_at: '2026-11-27T05:00:00Z',
      },
    },
    '/portfolios/9/digest/history': { body: [] },
    '/portfolios/9/calls': { body: { calls: [call], calibration: [] } },
    '/portfolios/9/positions': {
      body: {
        base_currency: 'EUR',
        as_of: '2026-11-27',
        total: '1000',
        positions: [],
        unpriced_instruments: [],
        unpriced_currencies: [],
      },
    },
    '/portfolios/9/exposure': { body: EMPTY_EXPOSURE },
    '/portfolios/9/risk': { body: NO_RISK },
    '/portfolios/9/stress': { body: NO_STRESS },
    '/ai/status': {
      body: {
        configured: true,
        provider: 'anthropic',
        model: 'claude-sonnet-5-5',
        cap_eur: '10',
        spent_eur: '3.4',
        privacy: false,
        web_search: false,
        web_search_available: true,
        endpoint_error: null,
      },
    },
  })

  await page.goto('/ai')
  await expect(page.getByRole('heading', { name: 'AI desk' })).toBeVisible()
  await expect(page.getByRole('link', { name: 'Nokia' })).toBeVisible()

  await expectNoHorizontalScroll(page)
  await expectNoSeriousViolations(page)
})

test('the populated discover page does not scroll sideways at 390 px', async ({ page }) => {
  await stubApi(page, { ...signedIn(), ...discoverStubs() })
  await page.goto('/discover')

  await expect(page.getByRole('heading', { name: 'Discover' })).toBeVisible()
  await expect(page.getByText('Cheap and broad.')).toBeVisible()

  await expectNoHorizontalScroll(page)
  await expectNoSeriousViolations(page)
})

test('the universe editor does not scroll sideways at 390 px', async ({ page }) => {
  await stubApi(page, {
    ...signedIn(),
    ...discoverStubs(),
    ...universeStubs(),
    // A long name and ISIN are the realistic worst case in a narrow row.
    '/universe': {
      body: [
        {
          ...ALPHA_IN_UNIVERSE,
          name: 'XtrackersMSCIWorldValueUCITSETF1CInstitutionalAccumulatingEURHedged',
          isin: 'IE00B4L5Y9830',
        },
      ],
    },
  })
  await page.goto('/discover')
  await page.getByRole('button', { name: 'Edit universe' }).click()

  await expect(page.getByRole('region', { name: 'Universe' })).toBeVisible()
  await expectNoHorizontalScroll(page)
})
