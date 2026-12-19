import { useState, type FormEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { ErrorText } from '@/components/Feedback'
import { Field } from '@/components/Field'
import { Button } from '@/components/ui/button'
import { checkFundIsin, saveFundIsin, type IsinMatch } from '@/lib/fundIsin'
import { useErrorMessage } from '@/lib/errors'

interface FundIsinFormProps {
  instrumentId: number
  /** Re-reads the page after the ISIN is stored. */
  onSaved: () => Promise<void>
}

/** Adds the ISIN of a fund stored without one, once the user confirms the fund
 * it names: share classes differ by a letter, and the wrong one prices wrong. */
export function FundIsinForm({ instrumentId, onSaved }: FundIsinFormProps) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const [isin, setIsin] = useState('')
  const [match, setMatch] = useState<IsinMatch | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  async function run(step: () => Promise<void>) {
    setBusy(true)
    setError(null)
    try {
      await step()
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  function check(event: FormEvent) {
    event.preventDefault()
    void run(async () => setMatch(await checkFundIsin(instrumentId, isin.trim())))
  }

  function save(found: IsinMatch) {
    void run(async () => {
      await saveFundIsin(instrumentId, found.isin)
      await onSaved()
    })
  }

  return (
    <div className="mt-4 space-y-3 border-t border-sf-divider pt-4">
      <p className="text-sm text-sf-text-muted">{t('holding.isin.missing')}</p>
      {match === null ? (
        <form
          aria-label={t('holding.isin.title')}
          className="flex flex-wrap items-end gap-2"
          onSubmit={check}
        >
          <Field
            label={t('holding.isin.label')}
            name="fund_isin"
            value={isin}
            maxLength={12}
            autoComplete="off"
            onChange={(event) => setIsin(event.target.value)}
          />
          <Button type="submit" disabled={busy || isin.trim() === ''}>
            {busy ? t('holding.isin.checking') : t('holding.isin.check')}
          </Button>
        </form>
      ) : (
        <div role="group" aria-label={t('holding.isin.title')} className="space-y-2">
          <p className="text-sm break-words">
            {t('holding.isin.confirm', { isin: match.isin, name: match.name })}
          </p>
          <div className="flex flex-wrap gap-2">
            <Button type="button" disabled={busy} onClick={() => save(match)}>
              {busy ? t('holding.isin.saving') : t('holding.isin.save')}
            </Button>
            <Button
              type="button"
              variant="ghost"
              disabled={busy}
              onClick={() => {
                setMatch(null)
                setError(null)
              }}
            >
              {t('holding.isin.change')}
            </Button>
          </div>
        </div>
      )}
      {error ? <ErrorText>{error}</ErrorText> : null}
    </div>
  )
}
