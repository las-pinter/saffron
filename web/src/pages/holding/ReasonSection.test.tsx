import { fireEvent, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { I18nextProvider } from 'react-i18next'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import { fakeApi, type Routes } from '@/test/fakeApi'
import { NO_REASON, REASON } from '@/test/reportFixtures'
import { ReasonSection } from './ReasonSection'

function renderSection(canWrite = true) {
  render(
    <I18nextProvider i18n={i18n}>
      <ReasonSection portfolioId={7} instrumentId={3} canWrite={canWrite} />
    </I18nextProvider>,
  )
}

/** The read, plus the write and the removal the section can make. */
function routes(saved = REASON): Routes {
  return {
    'GET /portfolios/7/instruments/3/reason': { body: NO_REASON },
    'PUT /portfolios/7/instruments/3/reason': { body: saved },
    'DELETE /portfolios/7/instruments/3/reason': { status: 204 },
  }
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('ReasonSection', () => {
  it('takes a reason and shows the saved words', async () => {
    const calls = fakeApi(routes())
    renderSection()

    await userEvent.click(await screen.findByRole('button', { name: 'Write a reason' }))
    await userEvent.type(screen.getByLabelText('Your reason'), REASON.reason ?? '')
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))

    expect(await screen.findByText(REASON.reason ?? '')).toBeInTheDocument()
    const sent = calls.find((call) => call.method === 'PUT')
    expect(sent?.body).toEqual({
      reason: 'A cheap stake in the network business.',
      broken: false,
    })
    // The editor closes once the words are stored.
    expect(screen.queryByLabelText('Your reason')).toBeNull()
  })

  it('refuses a draft longer than the API takes', async () => {
    fakeApi(routes())
    renderSection()

    await userEvent.click(await screen.findByRole('button', { name: 'Write a reason' }))
    // 1000 characters are taken; one more is not.
    const field = screen.getByLabelText('Your reason')
    fireEvent.change(field, { target: { value: 'a'.repeat(1000) } })
    expect(screen.getByText('1000 of 1000 characters')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Save' })).toBeEnabled()
    fireEvent.change(field, { target: { value: 'a'.repeat(1001) } })
    expect(screen.getByText('A reason is at most 1000 characters.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled()
    // The API trims before it counts, so trailing spaces do not use the room up.
    fireEvent.change(field, { target: { value: `${'a'.repeat(1000)}   ` } })
    expect(screen.getByText('1000 of 1000 characters')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Save' })).toBeEnabled()
  })

  it('marks a reason broken and shows the day', async () => {
    fakeApi({
      ...routes({ ...REASON, broken_at: '2026-11-25' }),
      'GET /portfolios/7/instruments/3/reason': { body: REASON },
    })
    renderSection()

    await userEvent.click(await screen.findByRole('button', { name: 'Mark it broken' }))

    expect(await screen.findByText(/Marked broken on 25\/11\/2026\./)).toBeInTheDocument()
    // A broken reason offers the way back, not another mark.
    expect(screen.getByRole('button', { name: 'Mark it whole again' })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Mark it broken' })).toBeNull()
  })

  it('removes a reason', async () => {
    fakeApi({
      ...routes(),
      'GET /portfolios/7/instruments/3/reason': { body: REASON },
    })
    renderSection()

    await userEvent.click(await screen.findByRole('button', { name: 'Remove' }))

    expect(await screen.findByText('No reason written yet.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Write a reason' })).toBeInTheDocument()
  })

  it('reads a reason without offering to change it to a viewer', async () => {
    fakeApi({
      ...routes(),
      'GET /portfolios/7/instruments/3/reason': { body: REASON },
    })
    renderSection(false)

    expect(await screen.findByText(REASON.reason ?? '')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Edit' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Remove' })).toBeNull()
  })

  it('shows a failed save as an error', async () => {
    fakeApi({
      ...routes(),
      'PUT /portfolios/7/instruments/3/reason': {
        status: 400,
        body: { error: 'invalid_reason', message: 'a reason is not blank' },
      },
    })
    renderSection()

    await userEvent.click(await screen.findByRole('button', { name: 'Write a reason' }))
    await userEvent.type(screen.getByLabelText('Your reason'), 'x')
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))

    expect(await screen.findByText('a reason is not blank')).toBeInTheDocument()
    // The draft is kept, so the words are not lost to a failure.
    expect(screen.getByLabelText('Your reason')).toHaveValue('x')
  })
})
