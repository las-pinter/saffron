import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { DateField } from '@/components/DateField'
import { ErrorText, NoticeText } from '@/components/Feedback'
import { Field } from '@/components/Field'
import { Button } from '@/components/ui/button'
import { api } from '@/lib/api'
import { useErrorMessage } from '@/lib/errors'
import { todayIso } from '@/lib/format'

interface ManualPriceFormProps {
  instrumentId: number
  currency: string
  /** Re-reads the page after a price is stored. */
  onSaved: () => Promise<void>
}

/** Enters a price for a day on an instrument no provider prices. */
export function ManualPriceForm({ instrumentId, currency, onSaved }: ManualPriceFormProps) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const [date, setDate] = useState(todayIso)
  const [close, setClose] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [saved, setSaved] = useState(false)

  async function save() {
    setBusy(true)
    setError(null)
    setSaved(false)
    try {
      await api.put(`/instruments/${instrumentId}/prices/${date}`, { close })
      setClose('')
      setSaved(true)
      await onSaved()
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="mt-4 space-y-3 border-t border-sf-divider pt-4">
      <p className="text-sm text-sf-text-muted">{t('holding.manualPriceHint')}</p>
      <div className="flex flex-wrap items-end gap-2">
        <DateField
          label={t('holding.manualPriceDate')}
          name="manual_price_date"
          value={date}
          onChange={(day) => {
            setDate(day)
            setSaved(false)
          }}
        />
        <Field
          label={t('holding.manualPriceClose', { currency })}
          name="manual_price_close"
          inputMode="decimal"
          value={close}
          onChange={(event) => {
            setClose(event.target.value)
            setSaved(false)
          }}
        />
        <Button
          type="button"
          disabled={busy || date === '' || close.trim() === ''}
          onClick={() => void save()}
        >
          {busy ? t('holding.manualPriceSaving') : t('holding.manualPriceSave')}
        </Button>
      </div>
      {saved ? <NoticeText>{t('holding.manualPriceSaved')}</NoticeText> : null}
      {error ? <ErrorText>{error}</ErrorText> : null}
    </div>
  )
}
