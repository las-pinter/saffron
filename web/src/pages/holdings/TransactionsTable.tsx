import { useTranslation } from 'react-i18next'
import { ConfirmButton } from '@/components/ConfirmButton'
import { Button } from '@/components/ui/button'
import {
  accountName,
  formatMoney,
  formatQuantity,
  isAccountClosed,
  transactionAmount,
  type Account,
  type Instrument,
  type Transaction,
} from '@/lib/book'
import { formatDate } from '@/lib/format'

/** The book table's extra columns and its per-row actions. */
export interface BookTableControls {
  instruments: Map<number, Instrument>
  readOnly: boolean
  busy: boolean
  onEdit: (row: Transaction) => void
  onRemove: (id: number) => void
  /** A row action's accessible name, naming the kind, instrument, and date. */
  actionLabel: (key: string, row: Transaction) => string
}

interface TransactionsTableProps {
  rows: Transaction[]
  accounts: Account[] | null
  /** The book view adds the instrument, fee, note, and action columns. */
  book?: BookTableControls
}

/** The transaction rows, shared by the book and one instrument's page. */
export function TransactionsTable({ rows, accounts, book }: TransactionsTableProps) {
  const { t } = useTranslation()

  return (
    <div className="overflow-x-auto">
      <table className="w-full border-collapse text-sm">
        <thead>
          <tr className="text-left text-xs text-sf-text-muted">
            <th scope="col" className="py-2 pr-3 font-medium">
              {t('holdings.transactions.date')}
            </th>
            <th scope="col" className="py-2 pr-3 font-medium">
              {t('holdings.transactions.account')}
            </th>
            <th scope="col" className="py-2 pr-3 font-medium">
              {t('holdings.transactions.kind')}
            </th>
            {book ? (
              <th scope="col" className="py-2 pr-3 font-medium">
                {t('holdings.transactions.instrument')}
              </th>
            ) : null}
            <th scope="col" className="py-2 pr-3 text-right font-medium">
              {t('holdings.transactions.quantity')}
            </th>
            <th scope="col" className="py-2 pr-3 text-right font-medium">
              {t('holdings.transactions.price')}
            </th>
            <th
              scope="col"
              className={book ? 'py-2 pr-3 text-right font-medium' : 'py-2 text-right font-medium'}
            >
              {t('holdings.transactions.amount')}
            </th>
            {book ? (
              <>
                <th scope="col" className="py-2 pr-3 text-right font-medium">
                  {t('holdings.transactions.fee')}
                </th>
                <th scope="col" className="py-2 pr-3 font-medium">
                  {t('holdings.transactions.note')}
                </th>
              </>
            ) : null}
            {book && !book.readOnly ? (
              <th scope="col" className="py-2 font-medium">
                <span className="sr-only">{t('holdings.transactions.actions')}</span>
              </th>
            ) : null}
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => {
            const accountClosed = book ? isAccountClosed(accounts, row.account_id) : false
            const amount = transactionAmount(row)
            return (
              <tr
                key={row.id}
                className={
                  book ? 'border-t border-sf-divider align-top' : 'border-t border-sf-divider'
                }
              >
                <td className="py-2 pr-3 whitespace-nowrap">{formatDate(row.date)}</td>
                <td className="max-w-40 py-2 pr-3 break-words">
                  {accountName(accounts, row.account_id)}
                </td>
                <td className="py-2 pr-3 whitespace-nowrap">{t(`transactionKind.${row.kind}`)}</td>
                {book ? (
                  <td className="max-w-48 py-2 pr-3 break-words">
                    {row.instrument_id === null
                      ? '—'
                      : (book.instruments.get(row.instrument_id)?.name ?? `#${row.instrument_id}`)}
                  </td>
                ) : null}
                <td className="py-2 pr-3 text-right whitespace-nowrap">
                  {row.quantity === null ? '—' : formatQuantity(row.quantity)}
                </td>
                <td className="py-2 pr-3 text-right whitespace-nowrap">
                  {row.price === null ? '—' : formatMoney(row.price, row.currency)}
                </td>
                <td
                  className={
                    book
                      ? 'py-2 pr-3 text-right whitespace-nowrap'
                      : 'py-2 text-right whitespace-nowrap'
                  }
                >
                  {amount === null ? '—' : formatMoney(amount, row.currency)}
                </td>
                {book ? (
                  <>
                    <td className="py-2 pr-3 text-right whitespace-nowrap">
                      {formatMoney(row.fee, row.currency)}
                    </td>
                    <td className="max-w-48 py-2 pr-3 break-words">{row.note ?? ''}</td>
                  </>
                ) : null}
                {book && !book.readOnly ? (
                  <td className="py-2">
                    <div className="flex flex-wrap gap-1">
                      {accountClosed ? null : (
                        <Button
                          type="button"
                          variant="ghost"
                          disabled={book.busy}
                          aria-label={book.actionLabel('edit', row)}
                          onClick={() => book.onEdit(row)}
                        >
                          {t('holdings.transactions.edit')}
                        </Button>
                      )}
                      {accountClosed ? null : (
                        <ConfirmButton
                          label={t('holdings.transactions.delete')}
                          confirmLabel={t('holdings.transactions.confirmDelete')}
                          labelFor={book.actionLabel('delete', row)}
                          confirmLabelFor={book.actionLabel('confirmDelete', row)}
                          busy={book.busy}
                          onConfirm={() => book.onRemove(row.id)}
                        />
                      )}
                    </div>
                  </td>
                ) : null}
              </tr>
            )
          })}
        </tbody>
      </table>
    </div>
  )
}
