import { render, screen } from '@testing-library/react'
import { I18nextProvider } from 'react-i18next'
import { describe, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import type { Transaction } from '@/lib/book'
import { ACCOUNT, BUY, NOKIA } from '@/test/bookFixtures'
import { TransactionsTable, type BookTableControls } from './TransactionsTable'

const CONTROLS: BookTableControls = {
  instruments: new Map([[NOKIA.id, NOKIA]]),
  readOnly: false,
  busy: false,
  onEdit: vi.fn<(row: Transaction) => void>(),
  onRemove: vi.fn<(id: number) => void>(),
  actionLabel: () => 'edit transaction',
}

function draw(book?: BookTableControls) {
  render(
    <I18nextProvider i18n={i18n}>
      <TransactionsTable rows={[BUY]} accounts={[ACCOUNT]} book={book} />
    </I18nextProvider>,
  )
}

function headers() {
  return screen.getAllByRole('columnheader').map((cell) => cell.textContent)
}

describe('TransactionsTable', () => {
  it('renders the common columns without the book extras', () => {
    draw()

    expect(headers()).toEqual(['Date', 'Account', 'Kind', 'Units', 'Price', 'Amount'])
  })

  it('adds the book columns and its actions', () => {
    draw(CONTROLS)

    expect(headers()).toEqual([
      'Date',
      'Account',
      'Kind',
      'Instrument',
      'Units',
      'Price',
      'Amount',
      'Fee',
      'Note',
      'Actions',
    ])
  })

  it('drops the action column for a read-only book', () => {
    draw({ ...CONTROLS, readOnly: true })

    expect(headers()).toEqual([
      'Date',
      'Account',
      'Kind',
      'Instrument',
      'Units',
      'Price',
      'Amount',
      'Fee',
      'Note',
    ])
  })
})
