/** The universe editor: what the daily scan looks at, and each instrument's TER. */

import { useCallback, useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { ConfirmButton } from '@/components/ConfirmButton'
import { ErrorText, NoticeText } from '@/components/Feedback'
import { Field } from '@/components/Field'
import { Button } from '@/components/ui/button'
import { useErrorMessage } from '@/lib/errors'
import {
  addToUniverse,
  readUniverse,
  removeFromUniverse,
  setUniverseFee,
  type UniverseItem,
} from '@/lib/universe'
import { InstrumentPicker, type PickedInstrument } from '@/pages/holdings/InstrumentPicker'

interface Props {
  /** Re-reads the discover page after the universe changed. */
  onChanged: () => void
}

/** The fee a row shows when it has no unsaved draft. */
function feeOf(item: UniverseItem): string {
  return item.fee_percent ?? ''
}

/** A blank fee means "unknown", which the server clears. */
function feeBody(text: string): string | null {
  const trimmed = text.trim()
  return trimmed === '' ? null : trimmed
}

const FIELD =
  'h-11 rounded-lg border border-sf-border bg-sf-surface-sunken px-3 text-sm text-foreground'

/** `/discover`: the administrator's grooming of the scan's universe. */
export function UniverseEditor({ onChanged }: Props) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const [items, setItems] = useState<UniverseItem[] | null>(null)
  const [query, setQuery] = useState('')
  const [picked, setPicked] = useState<PickedInstrument | null>(null)
  const [newFee, setNewFee] = useState('')
  const [drafts, setDrafts] = useState<Record<number, string>>({})
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)

  // A read that started before a newer one finished must not overwrite it.
  const latest = useRef(0)
  const load = useCallback(() => {
    const generation = ++latest.current
    return readUniverse().then((rows) => {
      if (latest.current === generation) setItems(rows)
    })
  }, [])

  useEffect(() => {
    load().catch((failure: unknown) => {
      setError(messageOf(failure))
    })
  }, [load, messageOf])

  function reset() {
    setBusy(true)
    setError(null)
    setNotice(null)
  }

  /** Replaces one row in place, so the list never needs a round trip for it. */
  function replace(stored: UniverseItem) {
    setItems((rows) =>
      (rows ?? []).map((row) => (row.instrument_id === stored.instrument_id ? stored : row)),
    )
  }

  /** The add landed: clear the form, tell the page, and refresh without failing it. */
  function finishAdd(line: string) {
    setPicked(null)
    setNewFee('')
    setNotice(line)
    onChanged()
    void load().catch((failure: unknown) => setError(messageOf(failure)))
  }

  /** Whether the stored fee is the typed one, comparing numbers rather than text. */
  function keeps(stored: string | null, typed: string): boolean {
    return stored !== null && Number.isFinite(Number(typed)) && Number(stored) === Number(typed)
  }

  async function add() {
    if (picked === null) return
    reset()
    const fee = feeBody(newFee)
    try {
      // The server keeps a known instrument's stored fee, so a second add updates it here.
      if ((items ?? []).some((row) => row.instrument_id === picked.id)) {
        // A blank field means "no new fee", never "clear the stored one".
        if (fee === null) {
          finishAdd(t('discover.universe.present', { name: picked.name }))
          return
        }
        const stored = await setUniverseFee(picked.id, fee)
        replace(stored)
        finishAdd(t('discover.universe.existing', { name: stored.name }))
        return
      }
      let stored = await addToUniverse(picked.id, fee)
      // A list read before another session's add reaches this path; the server keeps
      // its fee, so a typed one is applied here rather than merely mentioned.
      const kept = fee !== null && !keeps(stored.fee_percent, fee)
      if (kept) stored = await setUniverseFee(picked.id, fee)
      replace(stored)
      finishAdd(
        kept
          ? t('discover.universe.existing', { name: stored.name })
          : t('discover.universe.added'),
      )
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  async function saveFee(item: UniverseItem) {
    const draft = drafts[item.instrument_id] ?? feeOf(item)
    reset()
    try {
      const stored = await setUniverseFee(item.instrument_id, feeBody(draft))
      replace(stored)
      setDrafts((current) => {
        const rest = { ...current }
        delete rest[item.instrument_id]
        return rest
      })
      onChanged()
      setNotice(t('discover.universe.saved'))
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  async function remove(item: UniverseItem) {
    reset()
    try {
      await removeFromUniverse(item.instrument_id)
      setItems((rows) => (rows ?? []).filter((row) => row.instrument_id !== item.instrument_id))
      onChanged()
      setNotice(t('discover.universe.removed', { name: item.name }))
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  const needle = query.trim().toLowerCase()
  const shown = (items ?? []).filter(
    (item) =>
      needle === '' ||
      [item.name, item.symbol, item.isin].some((text) => text?.toLowerCase().includes(needle)),
  )

  return (
    <section
      id="universe-editor"
      aria-labelledby="universe-title"
      className="rounded-2xl border border-border bg-sf-surface p-5 sm:p-6"
    >
      <h2 id="universe-title" className="font-heading text-lg font-semibold tracking-tight">
        {t('discover.universe.title')}
      </h2>
      <p className="mt-1 text-sm text-sf-text-muted">{t('discover.universe.hint')}</p>

      <div className="mt-4 space-y-3">
        <InstrumentPicker value={picked} onPick={setPicked} />
        <div className="flex flex-wrap items-end gap-2">
          <div className="w-32">
            <Field
              label={t('discover.universe.fee')}
              name="universe_new_fee"
              inputMode="decimal"
              placeholder="0.20"
              value={newFee}
              onChange={(event) => setNewFee(event.target.value)}
            />
          </div>
          <Button type="button" disabled={busy || picked === null} onClick={() => void add()}>
            {t('discover.universe.add')}
          </Button>
        </div>
      </div>

      {error === null ? null : (
        <div className="mt-3">
          <ErrorText>{error}</ErrorText>
        </div>
      )}
      {notice === null ? null : (
        <div className="mt-3">
          <NoticeText>{notice}</NoticeText>
        </div>
      )}

      <div className="mt-4">
        <Field
          label={t('discover.universe.filter')}
          name="universe_filter"
          type="search"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
      </div>

      {items === null ? (
        error === null ? (
          <p role="status" className="mt-4 text-sm text-sf-text-muted">
            {t('common.loading')}
          </p>
        ) : null
      ) : shown.length === 0 ? (
        <p className="mt-4 text-sm text-sf-text-muted">
          {items.length === 0 ? t('discover.universe.empty') : t('discover.universe.noMatch')}
        </p>
      ) : (
        <ul className="mt-3 divide-y divide-sf-divider">
          {shown.map((item) => {
            const draft = drafts[item.instrument_id] ?? feeOf(item)
            return (
              <li
                key={item.instrument_id}
                className="flex flex-wrap items-center gap-2 py-2 text-sm"
              >
                <div className="min-w-0 flex-1">
                  <p className="font-medium break-words">{item.name}</p>
                  <p className="text-xs text-sf-text-muted">
                    {[item.symbol, item.isin, item.currency].filter(Boolean).join(' · ')}
                  </p>
                </div>
                <input
                  aria-label={t('discover.universe.feeFor', { name: item.name })}
                  inputMode="decimal"
                  placeholder="—"
                  className={`w-20 ${FIELD}`}
                  value={draft}
                  onChange={(event) =>
                    setDrafts((current) => ({
                      ...current,
                      [item.instrument_id]: event.target.value,
                    }))
                  }
                />
                <Button
                  type="button"
                  variant="outline"
                  aria-label={t('discover.universe.saveFor', { name: item.name })}
                  disabled={busy || draft === feeOf(item)}
                  onClick={() => void saveFee(item)}
                >
                  {t('discover.universe.save')}
                </Button>
                <ConfirmButton
                  label={t('discover.universe.remove')}
                  confirmLabel={t('discover.universe.confirmRemove')}
                  labelFor={t('discover.universe.removeFor', { name: item.name })}
                  confirmLabelFor={t('discover.universe.confirmRemoveFor', { name: item.name })}
                  busy={busy}
                  onConfirm={() => remove(item)}
                />
              </li>
            )
          })}
        </ul>
      )}
    </section>
  )
}
