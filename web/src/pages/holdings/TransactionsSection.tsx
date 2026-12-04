import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { ErrorText, NoticeText } from '@/components/Feedback'
import { Button } from '@/components/ui/button'
import { api } from '@/lib/api'
import type { Account, AccountHoldings, Instrument, Transaction } from '@/lib/book'
import { useErrorMessage } from '@/lib/errors'
import { formatDate } from '@/lib/format'
import { quickPicks } from './quickPicks'
import { TransactionForm, type TransactionPreset } from './TransactionForm'
import { TransactionsTable } from './TransactionsTable'

interface TransactionsSectionProps {
  portfolioId: number
  accounts: Account[] | null
  transactions: Transaction[] | null
  holdings: AccountHoldings[] | null
  instruments: Map<number, Instrument>
  readOnly: boolean
  /** A row action elsewhere asked to start a new row with these values. */
  preset: TransactionPreset | null
  onPresetCleared: () => void
  reload: () => Promise<void>
}

/** The transaction list and the add/edit form above it. */
export function TransactionsSection({
  portfolioId,
  accounts,
  transactions,
  holdings,
  instruments,
  readOnly,
  preset,
  onPresetCleared,
  reload,
}: TransactionsSectionProps) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const [editing, setEditing] = useState<Transaction | 'new' | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)

  // A preset request from a position row takes over the form until it is done.
  const opening = preset !== null ? 'new' : editing
  const formRef = useRef<HTMLFormElement>(null)

  // The row action opens the form in this card; bring it into view and focus it.
  useEffect(() => {
    if (preset === null) return
    formRef.current?.scrollIntoView?.({ block: 'center' })
    formRef.current?.focus()
  }, [preset])

  const openAccounts = (accounts ?? []).filter((account) => account.closed_at === null)
  const rows = [...(transactions ?? [])].reverse()

  // Two rows can share a day, so the action names say what the row is.
  function actionLabel(key: string, row: Transaction) {
    const names = {
      kind: t(`transactionKind.${row.kind}`).toLowerCase(),
      instrument:
        row.instrument_id === null ? null : (instruments.get(row.instrument_id)?.name ?? null),
      date: formatDate(row.date),
    }
    return names.instrument
      ? t(`holdings.transactions.${key}Named`, names)
      : t(`holdings.transactions.${key}NamedPlain`, names)
  }

  async function remove(id: number) {
    setBusy(true)
    setError(null)
    setNotice(null)
    try {
      await api.delete(`/portfolios/${portfolioId}/transactions/${id}`)
      await reload()
      setNotice(t('holdings.transactions.deleted'))
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  async function saved(message: string) {
    setEditing(null)
    onPresetCleared()
    await reload()
    setNotice(message)
    setError(null)
  }

  return (
    <Card
      title={t('holdings.transactions.title')}
      description={t('holdings.transactions.description')}
    >
      {error ? <ErrorText>{error}</ErrorText> : null}
      {notice ? <NoticeText>{notice}</NoticeText> : null}
      {transactions === null ? (
        <p role="status" className="text-sm text-sf-text-muted">
          {t('common.loading')}
        </p>
      ) : null}
      {transactions?.length === 0 && opening === null ? (
        <p className="text-sm text-sf-text-muted">{t('holdings.transactions.empty')}</p>
      ) : null}

      {opening !== null ? (
        <TransactionForm
          key={
            preset !== null
              ? `preset-${preset.instrument.id}-${preset.accountId ?? 'none'}`
              : opening === 'new'
                ? 'new'
                : opening.id
          }
          portfolioId={portfolioId}
          accounts={openAccounts}
          instruments={instruments}
          quickPicks={quickPicks(transactions, holdings, instruments)}
          preset={preset}
          formRef={formRef}
          initial={opening === 'new' ? null : opening}
          onSaved={saved}
          onCancel={() => {
            setEditing(null)
            onPresetCleared()
          }}
        />
      ) : readOnly ? null : (
        <div className="mb-4">
          <Button
            type="button"
            className="h-10"
            disabled={openAccounts.length === 0}
            onClick={() => setEditing('new')}
          >
            {t('holdings.transactions.add')}
          </Button>
        </div>
      )}

      {transactions && transactions.length > 0 ? (
        <TransactionsTable
          rows={rows}
          accounts={accounts}
          book={{
            instruments,
            readOnly,
            busy,
            onEdit: (row) => {
              onPresetCleared()
              setEditing(row)
            },
            onRemove: remove,
            actionLabel,
          }}
        />
      ) : null}
    </Card>
  )
}
