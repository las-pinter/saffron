import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { NoticeText } from '@/components/Feedback'
import { Button } from '@/components/ui/button'
import type { Account, AccountHoldings, Instrument, Transaction } from '@/lib/book'
import { TransactionForm } from '../holdings/TransactionForm'
import { TransactionsTable } from '../holdings/TransactionsTable'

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
        <TransactionsTable rows={rows} accounts={accounts} />
      )}
    </Card>
  )
}
