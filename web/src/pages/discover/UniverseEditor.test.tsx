import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { UniverseItem } from '@/lib/universe'
import { fakeApi, type Routes } from '@/test/fakeApi'
import { BOB, LAS, signedIn } from '@/test/fixtures'
import { renderApp } from '@/test/renderApp'

afterEach(() => {
  vi.unstubAllGlobals()
})

const PORTFOLIO = {
  id: 7,
  name: 'Household',
  base_currency: 'EUR',
  benchmark_instrument_id: null,
  role: 'owner',
  owner: { id: 1, username: 'las', display_name: 'Laszlo' },
  created_at: '2026-11-20T09:00:00Z',
  archived_at: null,
}

const ALPHA: UniverseItem = {
  instrument_id: 1,
  name: 'Alpha ETF',
  kind: 'etf',
  isin: 'IE00B4L5Y983',
  currency: 'EUR',
  symbol: 'ALPHA.DE',
  asset_class: 'equity',
  region: 'global',
  fee_percent: '0.2',
  return_6m: '10',
  drawdown: '4',
  as_of: '2026-11-24',
  checked_at: '2026-11-25T06:00:00Z',
}

const BETA: UniverseItem = { ...ALPHA, instrument_id: 2, name: 'Beta Oyj', symbol: 'BETA.HE' }

const DISCOVER = { scanned_day: null, allocation: [], candidates: [], reviewed_day: null }

function routes(universe: UniverseItem[]): Routes {
  return {
    'GET /auth/state': signedIn(LAS),
    'GET /portfolios': { body: [PORTFOLIO] },
    'GET /portfolios/7/discover': { body: DISCOVER },
    'GET /universe': { body: universe },
  }
}

async function openEditor() {
  renderApp('/discover')
  await userEvent.click(await screen.findByRole('button', { name: 'Edit universe' }))
  return within(await screen.findByRole('region', { name: 'Universe' }))
}

describe('the universe editor', () => {
  it('is offered to an administrator only', async () => {
    fakeApi({ ...routes([ALPHA]), 'GET /auth/state': signedIn(BOB) })
    renderApp('/discover')

    await screen.findByText(
      'The scan has not run yet. It runs once a day at 08:00; an administrator can also run it now.',
    )
    expect(screen.queryByRole('button', { name: 'Edit universe' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Scan now' })).toBeNull()
  })

  it('lists the universe with its fees', async () => {
    fakeApi(routes([ALPHA, BETA]))
    renderApp('/discover')
    const toggle = await screen.findByRole('button', { name: 'Edit universe' })
    // Points at the region only while the region exists.
    expect(toggle).not.toHaveAttribute('aria-controls')
    await userEvent.click(toggle)
    expect(toggle).toHaveAttribute('aria-controls', 'universe-editor')

    const editor = within(await screen.findByRole('region', { name: 'Universe' }))
    expect(await editor.findByText('Alpha ETF')).toBeInTheDocument()
    expect(editor.getByLabelText('Fee percent for Alpha ETF')).toHaveValue('0.2')
    expect(editor.getByText('Beta Oyj')).toBeInTheDocument()
  })

  it('adds an instrument the picker found', async () => {
    const listed: UniverseItem[] = [ALPHA]
    const calls = fakeApi({
      ...routes([ALPHA]),
      'GET /instruments/lookup': {
        body: {
          isin: null,
          results: [
            {
              provider: 'yahoo',
              symbol: 'NEW.DE',
              name: 'New Fund',
              kind: 'fund',
              exchange: 'Xetra',
              instrument_id: 9,
            },
          ],
        },
      },
      'GET /instruments/9': {
        body: { id: 9, name: 'New Fund', currency: 'EUR', kind: 'fund' },
      },
      'GET /universe': () => ({ body: listed }),
      'POST /universe': () => {
        const added = {
          ...ALPHA,
          instrument_id: 9,
          name: 'New Fund',
          symbol: 'NEW.DE',
          fee_percent: '0.35',
        }
        listed.push(added)
        return { status: 201, body: added }
      },
    })
    const editor = await openEditor()

    await userEvent.type(editor.getByLabelText('Find an instrument'), 'new')
    await userEvent.click(editor.getByRole('button', { name: 'Search' }))
    await userEvent.click(await editor.findByRole('button', { name: /New Fund/ }))
    await userEvent.type(editor.getByLabelText('Fee %'), '0.35')
    await userEvent.click(editor.getByRole('button', { name: 'Add to universe' }))

    const posted = calls.find((call) => call.method === 'POST' && call.path === '/universe')
    expect(posted?.body).toEqual({ instrument_id: 9, fee_percent: '0.35' })
    expect(await editor.findByText('Added to the universe.')).toBeInTheDocument()
    expect(editor.getByText('New Fund')).toBeInTheDocument()
    expect(editor.getByLabelText('Fee percent for New Fund')).toHaveValue('0.35')
  })

  it('updates the fee of an instrument already in the universe', async () => {
    const calls = fakeApi({
      ...routes([ALPHA]),
      'GET /instruments/lookup': {
        body: {
          isin: null,
          results: [
            {
              provider: 'yahoo',
              symbol: 'ALPHA.DE',
              name: 'Alpha ETF',
              kind: 'etf',
              exchange: 'Xetra',
              instrument_id: 1,
            },
          ],
        },
      },
      'GET /instruments/1': {
        body: { id: 1, name: 'Alpha ETF', currency: 'EUR', kind: 'etf' },
      },
      'PATCH /universe/1': { body: { ...ALPHA, fee_percent: '0.35' } },
    })
    const editor = await openEditor()

    await userEvent.type(editor.getByLabelText('Find an instrument'), 'alpha')
    await userEvent.click(editor.getByRole('button', { name: 'Search' }))
    await userEvent.click(await editor.findByRole('button', { name: /ALPHA\.DE/ }))
    await userEvent.type(editor.getByLabelText('Fee %'), '0.35')
    await userEvent.click(editor.getByRole('button', { name: 'Add to universe' }))

    // A known instrument is never posted again; its fee is patched instead.
    expect(calls.some((call) => call.method === 'POST' && call.path === '/universe')).toBe(false)
    const patched = calls.find((call) => call.method === 'PATCH')
    expect(patched?.path).toBe('/universe/1')
    expect(patched?.body).toEqual({ fee_percent: '0.35' })
    expect(
      await editor.findByText('Alpha ETF was already in the universe; its fee is saved.'),
    ).toBeInTheDocument()
  })

  it('shows a failed read without a lingering loading line', async () => {
    fakeApi({
      ...routes([]),
      'GET /universe': {
        status: 500,
        body: { error: 'internal', message: 'the universe cannot be read' },
      },
    })
    const editor = await openEditor()

    expect(await editor.findByRole('alert')).toHaveTextContent('the universe cannot be read')
    expect(editor.queryByText('Loading…')).toBeNull()
  })

  it('keeps a stored fee when a known instrument is added with a blank fee', async () => {
    const calls = fakeApi({
      ...routes([ALPHA]),
      'GET /instruments/lookup': {
        body: {
          isin: null,
          results: [
            {
              provider: 'yahoo',
              symbol: 'ALPHA.DE',
              name: 'Alpha ETF',
              kind: 'etf',
              exchange: 'Xetra',
              instrument_id: 1,
            },
          ],
        },
      },
      'GET /instruments/1': {
        body: { id: 1, name: 'Alpha ETF', currency: 'EUR', kind: 'etf' },
      },
    })
    const editor = await openEditor()

    await userEvent.type(editor.getByLabelText('Find an instrument'), 'alpha')
    await userEvent.click(editor.getByRole('button', { name: 'Search' }))
    await userEvent.click(await editor.findByRole('button', { name: /ALPHA\.DE/ }))
    await userEvent.click(editor.getByRole('button', { name: 'Add to universe' }))

    expect(calls.some((call) => call.method === 'PATCH')).toBe(false)
    expect(calls.some((call) => call.method === 'POST' && call.path === '/universe')).toBe(false)
    expect(await editor.findByText('Alpha ETF is already in the universe.')).toBeInTheDocument()
    expect(editor.getByLabelText('Fee percent for Alpha ETF')).toHaveValue('0.2')
  })

  it('applies a typed fee when the server already held the instrument', async () => {
    const calls = fakeApi({
      ...routes([]),
      'GET /instruments/lookup': {
        body: {
          isin: null,
          results: [
            {
              provider: 'yahoo',
              symbol: 'LATE.DE',
              name: 'Late Fund',
              kind: 'fund',
              exchange: 'Xetra',
              instrument_id: 11,
            },
          ],
        },
      },
      'GET /instruments/11': {
        body: { id: 11, name: 'Late Fund', currency: 'EUR', kind: 'fund' },
      },
      // The list read before another session's add; the server answers 200 with its fee.
      'POST /universe': {
        status: 200,
        body: { ...ALPHA, instrument_id: 11, name: 'Late Fund', fee_percent: '0.2' },
      },
      'PATCH /universe/11': {
        body: { ...ALPHA, instrument_id: 11, name: 'Late Fund', fee_percent: '0.35' },
      },
    })
    const editor = await openEditor()

    await userEvent.type(editor.getByLabelText('Find an instrument'), 'late')
    await userEvent.click(editor.getByRole('button', { name: 'Search' }))
    await userEvent.click(await editor.findByRole('button', { name: /LATE\.DE/ }))
    await userEvent.type(editor.getByLabelText('Fee %'), '0.35')
    await userEvent.click(editor.getByRole('button', { name: 'Add to universe' }))

    const patched = calls.find((call) => call.method === 'PATCH' && call.path === '/universe/11')
    expect(patched?.body).toEqual({ fee_percent: '0.35' })
    expect(
      await editor.findByText('Late Fund was already in the universe; its fee is saved.'),
    ).toBeInTheDocument()
  })

  it('saves a changed fee', async () => {
    const calls = fakeApi({
      ...routes([ALPHA]),
      'PATCH /universe/1': { body: { ...ALPHA, fee_percent: '0.25' } },
    })
    const editor = await openEditor()
    const field = await editor.findByLabelText('Fee percent for Alpha ETF')

    await userEvent.clear(field)
    await userEvent.type(field, '0.25')
    await userEvent.click(editor.getByRole('button', { name: 'Save the fee for Alpha ETF' }))

    const patched = calls.find((call) => call.method === 'PATCH')
    expect(patched?.path).toBe('/universe/1')
    expect(patched?.body).toEqual({ fee_percent: '0.25' })
    expect(await editor.findByText('Fee saved.')).toBeInTheDocument()
  })

  it('clears a fee when the field is emptied', async () => {
    const calls = fakeApi({
      ...routes([ALPHA]),
      'PATCH /universe/1': { body: { ...ALPHA, fee_percent: null } },
    })
    const editor = await openEditor()
    const field = await editor.findByLabelText('Fee percent for Alpha ETF')

    await userEvent.clear(field)
    await userEvent.click(editor.getByRole('button', { name: 'Save the fee for Alpha ETF' }))

    const patched = calls.find((call) => call.method === 'PATCH')
    expect(patched?.body).toEqual({ fee_percent: null })
    expect(await editor.findByText('Fee saved.')).toBeInTheDocument()
  })

  it('removes an instrument', async () => {
    const calls = fakeApi({
      ...routes([ALPHA, BETA]),
      'DELETE /universe/1': { status: 204 },
    })
    const editor = await openEditor()
    const row = (await editor.findByText('Alpha ETF')).closest('li') as HTMLElement

    await userEvent.click(
      within(row).getByRole('button', { name: 'Remove Alpha ETF from the universe' }),
    )
    await userEvent.click(
      within(row).getByRole('button', { name: 'Confirm removing Alpha ETF from the universe' }),
    )

    expect(calls.some((call) => call.method === 'DELETE' && call.path === '/universe/1')).toBe(true)
    expect(await editor.findByText('Alpha ETF removed from the universe.')).toBeInTheDocument()
    expect(editor.queryByText('Alpha ETF')).toBeNull()
    expect(editor.getByText('Beta Oyj')).toBeInTheDocument()
  })

  it('shows a refused fee as the server wrote it', async () => {
    fakeApi({
      ...routes([ALPHA]),
      'PATCH /universe/1': {
        status: 400,
        body: { error: 'invalid_fee', message: 'the fee is between 0 and 100 percent' },
      },
    })
    const editor = await openEditor()
    const field = await editor.findByLabelText('Fee percent for Alpha ETF')

    await userEvent.clear(field)
    await userEvent.type(field, '250')
    await userEvent.click(editor.getByRole('button', { name: 'Save the fee for Alpha ETF' }))

    expect(await editor.findByRole('alert')).toHaveTextContent(
      'the fee is between 0 and 100 percent',
    )
  })
})
