import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { NoticeText } from '@/components/Feedback'
import { Button } from '@/components/ui/button'
import {
  accountName,
  formatMoney,
  formatQuantity,
  type Account,
  type AccountHoldings,
  type Instrument,
  type Transaction,
} from '@/lib/book'
import { formatDate } from '@/lib/format'
import { TransactionForm } from '../holdings/TransactionForm'

interface HoldingTransactionsProps {
  portfolioId: number
  instrument: Instrument
  accounts: Account[] | null
  /** The portfolio holdings that hold this instrument. */
  lots: AccountHoldings[]
  rows: Transaction[]
  canWrite: boolean
  reload: () => Promise<void>
}

/** This instrument's own transactions, with an add action for editors. */
export function HoldingTransactions({
  portfolioId,
  instrument,
  accounts,
  lots,
  rows,
  canWrite,
  reload,
}: HoldingTransactionsProps) {
  const { t } = useTranslation()
  const [adding, setAdding] = useState(false)
  const [notice, setNotice] = useState<string | null>(null)

  const openAccounts = (accounts ?? []).filter((account) => account.closed_at === null)
  // Prefer the account already holding the instrument; any open one will do.
  const holdingAccount = lots.find((state) =>
    openAccounts.some((account) => account.id === state.account_id),
  )

  function saved(message: string) {
    setAdding(false)
    setNotice(message)
    void reload()
  }

  return (
    <Card title={t('holding.transactionsTitle')}>
      {notice ? <NoticeText>{notice}</NoticeText> : null}
      {adding ? (
        <TransactionForm
          portfolioId={portfolioId}
          accounts={openAccounts}
          instruments={new Map([[instrument.id, instrument]])}
          quickPicks={[]}
          preset={{
            instrument: {
              id: instrument.id,
              name: instrument.name,
              currency: instrument.currency,
            },
            accountId: holdingAccount?.account_id ?? openAccounts[0]?.id,
          }}
          initial={null}
          onSaved={saved}
          onCancel={() => setAdding(false)}
        />
      ) : canWrite ? (
        <div className="mb-4">
          <Button
            type="button"
            className="h-10"
            disabled={openAccounts.length === 0}
            onClick={() => {
              setNotice(null)
              setAdding(true)
            }}
          >
            {t('holdings.transactions.add')}
          </Button>
        </div>
      ) : null}
      {rows.length === 0 ? (
        adding ? null : (
          <p className="text-sm text-sf-text-muted">{t('holding.noTransactions')}</p>
        )
      ) : (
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
                <th scope="col" className="py-2 pr-3 text-right font-medium">
                  {t('holdings.transactions.quantity')}
                </th>
                <th scope="col" className="py-2 pr-3 text-right font-medium">
                  {t('holdings.transactions.price')}
                </th>
                <th scope="col" className="py-2 text-right font-medium">
                  {t('holdings.transactions.amount')}
                </th>
              </tr>
            </thead>
            <tbody>
              {rows.map((row) => (
                <tr key={row.id} className="border-t border-sf-divider">
                  <td className="py-2 pr-3 whitespace-nowrap">{formatDate(row.date)}</td>
                  <td className="max-w-40 py-2 pr-3 break-words">
                    {accountName(accounts, row.account_id)}
                  </td>
                  <td className="py-2 pr-3 whitespace-nowrap">
                    {t(`transactionKind.${row.kind}`)}
                  </td>
                  <td className="py-2 pr-3 text-right whitespace-nowrap">
                    {row.quantity === null ? '—' : formatQuantity(row.quantity)}
                  </td>
                  <td className="py-2 pr-3 text-right whitespace-nowrap">
                    {row.price === null ? '—' : formatMoney(row.price, row.currency)}
                  </td>
                  <td className="py-2 text-right whitespace-nowrap">
                    {row.amount === null ? '—' : formatMoney(row.amount, row.currency)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </Card>
  )
}
