import { useState, type KeyboardEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { ErrorText } from '@/components/Feedback'
import { Field, SelectField } from '@/components/Field'
import { Button } from '@/components/ui/button'
import { api } from '@/lib/api'
import type { Instrument, Lookup, LookupHit } from '@/lib/book'
import { useErrorMessage } from '@/lib/errors'

const KINDS = ['stock', 'etf', 'fund', 'bond', 'crypto', 'other'] as const

export interface PickedInstrument {
  id: number
  name: string
  currency: string
}

interface InstrumentPickerProps {
  value: PickedInstrument | null
  /** Offered above the search: the portfolio's recent and held instruments. */
  quickPicks?: PickedInstrument[]
  onPick: (instrument: PickedInstrument | null) => void
}

/** Finds an instrument by ticker, ISIN, or name, adding it to Saffron if new. */
export function InstrumentPicker({ value, quickPicks = [], onPick }: InstrumentPickerProps) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const [query, setQuery] = useState('')
  const [results, setResults] = useState<LookupHit[] | null>(null)
  const [isin, setIsin] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [manualOpen, setManualOpen] = useState(false)
  const [name, setName] = useState('')
  const [kind, setKind] = useState<string>('fund')
  const [currency, setCurrency] = useState('EUR')
  const [manualIsin, setManualIsin] = useState('')

  async function search() {
    setBusy(true)
    setError(null)
    try {
      const answer = await api.get<Lookup>(
        `/instruments/lookup?q=${encodeURIComponent(query.trim())}`,
      )
      setResults(answer.results.slice(0, 8))
      setIsin(answer.isin)
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  async function choose(hit: LookupHit) {
    setBusy(true)
    setError(null)
    try {
      // A hit Saffron does not know yet is added first, so the transaction can name it.
      const view = hit.instrument_id
        ? await api.get<Instrument>(`/instruments/${hit.instrument_id}`)
        : await api.post<Instrument>('/instruments', {
            symbol: hit.symbol,
            provider: hit.provider,
            ...(isin ? { isin } : {}),
          })
      pick({ id: view.id, name: view.name, currency: view.currency })
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  // A chosen instrument replaces the search; its old results must not linger.
  function pick(instrument: PickedInstrument) {
    setQuery('')
    setResults(null)
    setIsin(null)
    setManualOpen(false)
    onPick(instrument)
  }

  async function addManually() {
    setBusy(true)
    setError(null)
    try {
      const view = await api.post<Instrument>('/instruments', {
        provider: 'manual',
        name: name.trim(),
        kind,
        currency: currency.trim().toUpperCase(),
        ...(manualIsin.trim() ? { isin: manualIsin.trim().toUpperCase() } : {}),
      })
      setName('')
      setManualIsin('')
      pick({ id: view.id, name: view.name, currency: view.currency })
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  // The picker sits inside the transaction form; Enter in a manual field must
  // not submit that form.
  function keepEnter(event: KeyboardEvent) {
    if (event.key === 'Enter') {
      event.preventDefault()
    }
  }

  if (value) {
    return (
      <div className="rounded-lg border border-sf-border bg-sf-surface-sunken px-3 py-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p className="min-w-0 text-sm break-words">
            {value.name} <span className="text-xs text-sf-text-muted">({value.currency})</span>
          </p>
          <Button type="button" variant="ghost" onClick={() => onPick(null)}>
            {t('holdings.instrument.change')}
          </Button>
        </div>
      </div>
    )
  }

  return (
    <div className="space-y-3">
      {quickPicks.length > 0 ? (
        <fieldset className="space-y-2">
          <legend className="text-xs text-sf-text-muted">
            {t('holdings.instrument.quickPicks')}
          </legend>
          <div className="flex flex-wrap gap-2">
            {quickPicks.map((picked) => (
              <Button
                key={picked.id}
                type="button"
                variant="outline"
                size="sm"
                onClick={() => pick(picked)}
              >
                {picked.name}
                <span className="text-xs text-sf-text-muted">({picked.currency})</span>
              </Button>
            ))}
          </div>
        </fieldset>
      ) : null}
      <div className="flex flex-wrap items-end gap-2">
        <div className="min-w-0 flex-1">
          <Field
            label={t('holdings.instrument.search')}
            name="instrument_search"
            hint={t('holdings.instrument.searchHint')}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter') {
                // The picker sits inside the transaction form; Enter must search here.
                event.preventDefault()
                void search()
              }
            }}
          />
        </div>
        <Button type="button" onClick={() => void search()} disabled={busy || query.trim() === ''}>
          {busy ? t('holdings.instrument.searching') : t('holdings.instrument.find')}
        </Button>
      </div>
      {error ? <ErrorText>{error}</ErrorText> : null}
      {results?.length === 0 ? (
        <p className="text-sm text-sf-text-muted">{t('holdings.instrument.none')}</p>
      ) : null}
      {results && results.length > 0 ? (
        <ul
          aria-live="polite"
          className="divide-y divide-sf-divider rounded-lg border border-sf-border"
        >
          {results.map((hit) => (
            <li key={`${hit.provider}:${hit.symbol}`}>
              <button
                type="button"
                disabled={busy}
                onClick={() => choose(hit)}
                className="flex min-h-11 w-full flex-wrap items-baseline justify-between gap-2 px-3 py-2 text-left text-sm hover:bg-sf-surface-sunken"
              >
                <span className="min-w-0 break-words">{hit.name}</span>
                <span className="text-xs text-sf-text-muted">
                  {hit.symbol}
                  {hit.exchange ? ` · ${hit.exchange}` : ''} · {t(`instrumentKind.${hit.kind}`)}
                </span>
              </button>
            </li>
          ))}
        </ul>
      ) : null}
      {manualOpen ? (
        <div
          role="group"
          aria-label={t('holdings.instrument.manual')}
          className="space-y-3 rounded-lg border border-sf-border p-3"
        >
          <p className="text-xs text-sf-text-muted">{t('holdings.instrument.manualHint')}</p>
          <Field
            label={t('holdings.instrument.name')}
            name="manual_instrument_name"
            value={name}
            onChange={(event) => setName(event.target.value)}
            onKeyDown={keepEnter}
          />
          <div className="flex flex-wrap gap-2">
            <SelectField
              label={t('holdings.instrument.kind')}
              name="manual_instrument_kind"
              value={kind}
              onChange={(event) => setKind(event.target.value)}
            >
              {KINDS.map((option) => (
                <option key={option} value={option}>
                  {t(`instrumentKind.${option}`)}
                </option>
              ))}
            </SelectField>
            <Field
              label={t('holdings.instrument.currency')}
              name="manual_instrument_currency"
              value={currency}
              maxLength={3}
              onChange={(event) => setCurrency(event.target.value)}
              onKeyDown={keepEnter}
            />
          </div>
          <Field
            label={t('holdings.instrument.isinOptional')}
            name="manual_instrument_isin"
            value={manualIsin}
            maxLength={12}
            onChange={(event) => setManualIsin(event.target.value)}
            onKeyDown={keepEnter}
          />
          <Button
            type="button"
            disabled={busy || name.trim() === '' || currency.trim() === ''}
            onClick={() => void addManually()}
          >
            {busy ? t('holdings.instrument.adding') : t('holdings.instrument.add')}
          </Button>
        </div>
      ) : (
        <Button type="button" variant="ghost" onClick={() => setManualOpen(true)}>
          {t('holdings.instrument.manual')}
        </Button>
      )}
    </div>
  )
}
