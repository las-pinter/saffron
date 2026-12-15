import { fireEvent, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { I18nextProvider } from 'react-i18next'
import { describe, expect, it } from 'vitest'
import { i18n } from '@/i18n'
import { DateField } from './DateField'

/** A field over a day state, with the reported day beside it. */
function Harness({ initial = '2026-11-20' }: { initial?: string }) {
  const [day, setDay] = useState(initial)
  return (
    <I18nextProvider i18n={i18n}>
      <DateField label="Date" name="date" value={day} onChange={setDay} />
      <button type="button" onClick={() => setDay('2026-12-24')}>
        Another day
      </button>
      <output data-testid="day">{day}</output>
    </I18nextProvider>
  )
}

function reported() {
  return screen.getByTestId('day')
}

describe('DateField', () => {
  it('shows a stored day as DD/MM/YYYY', () => {
    render(<Harness />)
    expect(screen.getByLabelText('Date')).toHaveValue('20/11/2026')
  })

  it('reports a typed day as YYYY-MM-DD', async () => {
    render(<Harness />)
    const input = screen.getByLabelText('Date')
    await userEvent.clear(input)
    await userEvent.type(input, '04/12/2026')
    expect(reported()).toHaveTextContent('2026-12-04')
  })

  it('normalizes a single-digit day on blur', async () => {
    render(<Harness />)
    const input = screen.getByLabelText('Date')
    await userEvent.clear(input)
    await userEvent.type(input, '4/1/2026')
    await userEvent.tab()
    expect(input).toHaveValue('04/01/2026')
    expect(reported()).toHaveTextContent('2026-01-04')
  })

  it('reports no day while the text is incomplete', async () => {
    render(<Harness />)
    const input = screen.getByLabelText('Date')
    await userEvent.clear(input)
    await userEvent.type(input, '04/12')
    expect(reported()).toBeEmptyDOMElement()
  })

  it('refuses a day the calendar does not have', async () => {
    render(<Harness />)
    const input = screen.getByLabelText('Date')
    await userEvent.clear(input)
    await userEvent.type(input, '31/02/2026')
    await userEvent.tab()
    expect(input).toHaveAttribute('aria-invalid', 'true')
    expect(screen.getByText('Enter the day as DD/MM/YYYY.')).toBeInTheDocument()
    expect(reported()).toBeEmptyDOMElement()
  })

  it('follows a day its parent changes from outside', async () => {
    render(<Harness />)
    expect(screen.getByLabelText('Date')).toHaveValue('20/11/2026')
    await userEvent.click(screen.getByRole('button', { name: 'Another day' }))
    expect(screen.getByLabelText('Date')).toHaveValue('24/12/2026')
  })

  it('follows a day its parent changes while the field has focus', async () => {
    render(<Harness />)
    const input = screen.getByLabelText('Date')
    await userEvent.click(input)
    fireEvent.click(screen.getByRole('button', { name: 'Another day' }))
    expect(input).toHaveValue('24/12/2026')
  })

  it('reports no day when cleared', async () => {
    render(<Harness />)
    await userEvent.clear(screen.getByLabelText('Date'))
    expect(reported()).toBeEmptyDOMElement()
  })
})
