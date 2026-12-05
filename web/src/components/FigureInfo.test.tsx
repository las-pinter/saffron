import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { ReactNode } from 'react'
import { I18nextProvider } from 'react-i18next'
import { describe, expect, it } from 'vitest'
import { i18n } from '@/i18n'
import { FigureInfo } from './FigureInfo'

function renderFigures(ui: ReactNode) {
  render(<I18nextProvider i18n={i18n}>{ui}</I18nextProvider>)
}

function figure() {
  renderFigures(
    <FigureInfo label="TWR">
      <p>Time-weighted return.</p>
    </FigureInfo>,
  )
  return screen.getByRole('button', { name: 'About TWR' })
}

describe('FigureInfo', () => {
  it('opens and closes the explanation', async () => {
    const button = figure()
    expect(screen.queryByText('Time-weighted return.')).toBeNull()

    await userEvent.click(button)

    expect(button).toHaveAttribute('aria-expanded', 'true')
    expect(screen.getByText('Time-weighted return.')).toBeInTheDocument()

    await userEvent.click(button)

    expect(button).toHaveAttribute('aria-expanded', 'false')
    expect(screen.queryByText('Time-weighted return.')).toBeNull()
  })

  it('closes on Escape and returns focus to the button', async () => {
    const button = figure()
    await userEvent.click(button)

    await userEvent.keyboard('{Escape}')

    expect(screen.queryByText('Time-weighted return.')).toBeNull()
    expect(button).toHaveFocus()
  })

  it('closes when the reader clicks elsewhere', async () => {
    const button = figure()
    await userEvent.click(button)

    await userEvent.click(document.body)

    expect(screen.queryByText('Time-weighted return.')).toBeNull()
  })

  it('opens by keyboard, moves focus into the note, and closes the other note', async () => {
    renderFigures(
      <>
        <FigureInfo label="TWR">
          <p>Time-weighted return.</p>
        </FigureInfo>
        <FigureInfo label="XIRR">
          <p>Money-weighted return.</p>
        </FigureInfo>
      </>,
    )
    const first = screen.getByRole('button', { name: 'About TWR' })
    const second = screen.getByRole('button', { name: 'About XIRR' })

    first.focus()
    await userEvent.keyboard('{Enter}')

    expect(first).toHaveAttribute('aria-expanded', 'true')
    expect(screen.getByText('Time-weighted return.')).toBeInTheDocument()
    expect(screen.getByRole('note')).toHaveFocus()

    second.focus()
    await userEvent.keyboard('{Enter}')

    expect(second).toHaveAttribute('aria-expanded', 'true')
    expect(screen.getByText('Money-weighted return.')).toBeInTheDocument()
    expect(screen.queryByText('Time-weighted return.')).toBeNull()
  })
})
