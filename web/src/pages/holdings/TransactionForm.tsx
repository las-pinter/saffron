import { useState, type FormEvent, type Ref } from 'react'
import { useTranslation } from 'react-i18next'
import { DateField } from '@/components/DateField'
import { ErrorText } from '@/components/Feedback'
import { Field, SelectField } from '@/components/Field'
import { Button } from '@/components/ui/button'
import { api } from '@/lib/api'
import {
  TRANSACTION_KINDS,
  kindAllowsFee,
  kindAllowsPrice,
  kindNeedsAmount,
  kindNeedsInstrument,
  kindNeedsPrice,
  kindNeedsQuantity,
  type Account,
  type Instrument,
  type Transaction,
  type TransactionKind,
} from '@/lib/book'
import { useErrorMessage } from '@/lib/errors'
import { todayIso } from '@/lib/format'
import { InstrumentPicker, type PickedInstrument } from './InstrumentPicker'
import { SellCostPreview } from './SellCostPreview'

/** Seeds a new row from the surface that opened the form. */
export interface TransactionPreset {
  instrument: PickedInstrument
  accountId?: number
}

interface TransactionFormProps {
  portfolioId: number
  /** Open accounts only; a closed account takes no new row or edit. */
  accounts: Account[]
  instruments: Map<number, Instrument>
  /** The instruments offered before the search in the picker. */
  quickPicks: PickedInstrument[]
  preset?: TransactionPreset | null
  /** Lets a host bring the form into view when it opens from elsewhere. */
  formRef?: Ref<HTMLFormElement>
  initial: Transaction | null
  onSaved: (message: string) => void
  onCancel: () => void
}

/** The add and edit form: the fields the chosen kind needs, and nothing more. */
export function TransactionForm({
  portfolioId,
  accounts,
  instruments,
  quickPicks,
  preset = null,
  formRef,
  initial,
  onSaved,
  onCancel,
}: TransactionFormProps) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const [kind, setKind] = useState<TransactionKind>(initial?.kind ?? 'buy')
  // An unlisted preset account would show a different option than it sends.
  const presetAccountId =
    preset !== null && accounts.some((row) => row.id === preset.accountId)
      ? preset.accountId
      : undefined
  const [accountId, setAccountId] = useState(
    initial?.account_id ?? presetAccountId ?? accounts[0]?.id ?? 0,
  )
  const [date, setDate] = useState(initial?.date ?? todayIso())
  const initialInstrument = initial?.instrument_id
    ? instruments.get(initial.instrument_id)
    : undefined
  const [instrument, setInstrument] = useState<PickedInstrument | null>(
    initialInstrument
      ? {
          id: initialInstrument.id,
          name: initialInstrument.name,
          currency: initialInstrument.currency,
        }
      : initial?.instrument_id
        ? { id: initial.instrument_id, name: `#${initial.instrument_id}`, currency: 'EUR' }
        : (preset?.instrument ?? null),
  )
  const [quantity, setQuantity] = useState(initial?.quantity ?? '')
  const [price, setPrice] = useState(initial?.price ?? '')
  const [amount, setAmount] = useState(initial?.amount ?? '')
  const [fee, setFee] = useState(initial?.fee ?? '')
  const [currency, setCurrency] = useState(initial?.currency ?? '')
  const [fxRate, setFxRate] = useState(initial?.fx_rate ?? '')
  const [note, setNote] = useState(initial?.note ?? '')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [dateAttempted, setDateAttempted] = useState(false)

  const account = accounts.find((row) => row.id === accountId)
  const effectiveCurrency = currency.trim() === '' ? (account?.currency ?? '') : currency
  const anotherCurrency = account !== undefined && effectiveCurrency !== account.currency
  const movingAccount = initial !== null && accountId !== initial.account_id
  // A moved row keeps its currency; the new account needs its rate to value it.
  const fxNeeded = movingAccount && anotherCurrency

  function changeAccount(id: number) {
    const next = accounts.find((row) => row.id === id)
    setAccountId(id)
    // A stored row keeps its own currency; only a new row adopts the account's.
    if (
      initial === null &&
      next &&
      (currency.trim() === '' || currency.trim() === account?.currency)
    ) {
      setCurrency(next.currency)
    }
    // A rate belongs to one currency pair; keep it while that pair is unchanged.
    if (next?.currency !== account?.currency) setFxRate('')
  }

  async function submit(event: FormEvent) {
    event.preventDefault()
    setError(null)
    if (accountId === 0) {
      setError(t('holdings.transactions.accountNeeded'))
      return
    }
    // The field shows the format error once this form asks it to.
    if (date === '') {
      setDateAttempted(true)
      return
    }
    if (kindNeedsInstrument(kind) && instrument === null) {
      setError(t('holdings.transactions.instrumentNeeded'))
      return
    }
    if (fxNeeded && fxRate.trim() === '') {
      setError(t('holdings.transactions.fxRateNeeded'))
      return
    }
    const body: Record<string, string | number> = {
      account_id: accountId,
      kind,
      date,
      ...(kindNeedsInstrument(kind) && instrument ? { instrument_id: instrument.id } : {}),
      ...(kindNeedsQuantity(kind) ? { quantity: quantity.trim() } : {}),
      ...(kindAllowsPrice(kind) && price.trim() !== '' ? { price: price.trim() } : {}),
      ...(kindNeedsAmount(kind) ? { amount: amount.trim() } : {}),
      ...(kindAllowsFee(kind) && fee.trim() !== '' ? { fee: fee.trim() } : {}),
      ...(anotherCurrency ? { currency: effectiveCurrency.toUpperCase() } : {}),
      ...(anotherCurrency && fxRate.trim() !== '' ? { fx_rate: fxRate.trim() } : {}),
      ...(note.trim() !== '' ? { note: note.trim() } : {}),
    }
    setBusy(true)
    try {
      const path = `/portfolios/${portfolioId}/transactions`
      if (initial) await api.patch(`${path}/${initial.id}`, body)
      else await api.post(path, body)
      onSaved(initial ? t('holdings.transactions.updated') : t('holdings.transactions.created'))
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  return (
    <form
      ref={formRef}
      tabIndex={-1}
      onSubmit={submit}
      aria-label={
        initial ? t('holdings.transactions.editTitle') : t('holdings.transactions.addTitle')
      }
      className="mt-4 space-y-4 rounded-xl border border-sf-border bg-sf-surface-sunken p-4"
    >
      <h3 className="font-heading text-base font-semibold">
        {initial ? t('holdings.transactions.editTitle') : t('holdings.transactions.addTitle')}
      </h3>
      <div className="grid gap-4 sm:grid-cols-2">
        <SelectField
          label={t('holdings.transactions.account')}
          name="account_id"
          value={accountId}
          onChange={(event) => changeAccount(Number(event.target.value))}
        >
          {accounts.map((row) => (
            <option key={row.id} value={row.id}>
              {row.name} ({row.currency})
            </option>
          ))}
        </SelectField>
        <SelectField
          label={t('holdings.transactions.kind')}
          name="kind"
          value={kind}
          onChange={(event) => setKind(event.target.value as TransactionKind)}
        >
          {TRANSACTION_KINDS.map((value) => (
            <option key={value} value={value}>
              {t(`transactionKind.${value}`)}
            </option>
          ))}
        </SelectField>
        <DateField
          label={t('holdings.transactions.date')}
          name="date"
          required
          revealInvalid={dateAttempted}
          value={date}
          onChange={setDate}
        />
        {kindNeedsQuantity(kind) ? (
          <Field
            label={
              kind === 'split'
                ? t('holdings.transactions.ratio')
                : t('holdings.transactions.quantity')
            }
            name="quantity"
            inputMode="decimal"
            required
            value={quantity}
            onChange={(event) => setQuantity(event.target.value)}
          />
        ) : null}
        {kindAllowsPrice(kind) ? (
          <Field
            label={t('holdings.transactions.price')}
            name="price"
            inputMode="decimal"
            required={kindNeedsPrice(kind)}
            hint={kind === 'transfer_in' ? t('holdings.transactions.priceTransferHint') : undefined}
            value={price}
            onChange={(event) => setPrice(event.target.value)}
          />
        ) : null}
        {kindNeedsAmount(kind) ? (
          <Field
            label={t('holdings.transactions.amount')}
            name="amount"
            inputMode="decimal"
            required
            hint={
              (kind === 'deposit' || kind === 'withdrawal') && account?.tracks_cash === false
                ? t('holdings.transactions.cashNotCountedHint')
                : undefined
            }
            value={amount}
            onChange={(event) => setAmount(event.target.value)}
          />
        ) : null}
        {kindAllowsFee(kind) ? (
          <Field
            label={t('holdings.transactions.fee')}
            name="fee"
            inputMode="decimal"
            value={fee}
            onChange={(event) => setFee(event.target.value)}
          />
        ) : null}
        <Field
          label={t('holdings.transactions.currency')}
          name="currency"
          maxLength={3}
          hint={t('holdings.transactions.currencyHint', { currency: account?.currency ?? '' })}
          value={currency}
          onChange={(event) => setCurrency(event.target.value)}
        />
        {anotherCurrency ? (
          <Field
            label={t('holdings.transactions.fxRate')}
            name="fx_rate"
            inputMode="decimal"
            hint={t('holdings.transactions.fxRateHint', { currency: account?.currency ?? '' })}
            value={fxRate}
            onChange={(event) => setFxRate(event.target.value)}
          />
        ) : null}
      </div>
      {kindNeedsInstrument(kind) ? (
        <InstrumentPicker value={instrument} quickPicks={quickPicks} onPick={setInstrument} />
      ) : null}
      <Field
        label={t('holdings.transactions.note')}
        name="note"
        autoComplete="off"
        spellCheck={false}
        value={note}
        onChange={(event) => setNote(event.target.value)}
      />
      {/* A stored sale is already in the book, so the engine would price a second
          sale on top of it; only a sale being entered shows the preview. */}
      {initial === null && kind === 'sell' && instrument !== null ? (
        <SellCostPreview
          portfolioId={portfolioId}
          instrumentId={instrument.id}
          accountId={accountId}
          quantity={quantity}
          price={price}
          fee={fee}
          day={date}
          otherCurrency={anotherCurrency}
        />
      ) : null}
      {error ? <ErrorText>{error}</ErrorText> : null}
      <div className="flex flex-wrap gap-2">
        <Button type="submit" className="h-10" disabled={busy}>
          {busy ? t('common.saving') : t('common.save')}
        </Button>
        <Button type="button" variant="ghost" className="h-10" onClick={onCancel}>
          {t('common.cancel')}
        </Button>
      </div>
    </form>
  )
}
