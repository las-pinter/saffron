import { render, screen } from '@testing-library/react'
import { I18nextProvider } from 'react-i18next'
import { describe, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import { formatMoney, transactionAmount, type Transaction } from '@/lib/book'
import { ACCOUNT, BUY, DIVIDEND, NOKIA } from '@/test/bookFixtures'
import { TransactionsTable, type BookTableControls } from './TransactionsTable'

const CONTROLS: BookTableControls = {
  instruments: new Map([[NOKIA.id, NOKIA]]),
  readOnly: false,
  busy: false,
  onEdit: vi.fn<(row: Transaction) => void>(),
  onRemove: vi.fn<(id: number) => void>(),
  actionLabel: () => 'edit transaction',
}

function draw(book?: BookTableControls, rows: Transaction[] = [BUY]) {
  render(
    <I18nextProvider i18n={i18n}>
      <TransactionsTable rows={rows} accounts={[ACCOUNT]} book={book} />
    </I18nextProvider>,
  )
}

function headers() {
  return screen.getAllByRole('columnheader').map((cell) => cell.textContent)
}

describe('transactionAmount', () => {
  it('keeps a stored cash amount', () => {
    expect(transactionAmount(DIVIDEND)).toBe('12')
  })

  it('values a unit trade from its units and price', () => {
    expect(transactionAmount(BUY)).toBe('500')
  })

  it('is null without an amount or a price', () => {
    expect(transactionAmount({ ...BUY, price: null })).toBeNull()
  })
})

describe('TransactionsTable', () => {
  it('renders the common columns without the book extras', () => {
    draw()

    expect(headers()).toEqual(['Date', 'Account', 'Kind', 'Units', 'Price', 'Amount'])
  })

  it('shows the trade value when no amount is stored', () => {
    draw()

    expect(screen.getByText(formatMoney('500', 'EUR'))).toBeInTheDocument()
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
