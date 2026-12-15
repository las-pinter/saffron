import { useCallback, useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { FigureInfo } from '@/components/FigureInfo'
import { ErrorText } from '@/components/Feedback'
import { Button } from '@/components/ui/button'
import { useErrorMessage } from '@/lib/errors'
import { formatDate } from '@/lib/format'
import type { Reason } from '@/lib/reasons'
import { clearReason, readReason, saveReason } from '@/lib/reasons'

/** The longest reason the API takes, in characters. */
const MAX_CHARS = 1000

interface SectionProps {
  portfolioId: number
  instrumentId: number
  canWrite: boolean
}

/** Why the owner holds this instrument, and whether that still holds. */
export function ReasonSection({ portfolioId, instrumentId, canWrite }: SectionProps) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const [stored, setStored] = useState<Reason | null>(null)
  const [draft, setDraft] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const apply = useCallback((next: Reason) => {
    setStored(next)
    setDraft(null)
    setError(null)
  }, [])

  useEffect(() => {
    let live = true
    readReason(portfolioId, instrumentId)
      .then((next) => {
        if (live) apply(next)
      })
      .catch((failure: unknown) => {
        if (live) setError(messageOf(failure))
      })
    return () => {
      live = false
    }
  }, [portfolioId, instrumentId, apply, messageOf])

  async function act(work: () => Promise<Reason>) {
    setBusy(true)
    setError(null)
    try {
      apply(await work())
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  const reason = stored?.reason ?? null
  const broken = stored?.broken_at ?? null
  const editing = draft !== null
  // Counted in characters of the trimmed text, as the API counts them, so a
  // draft the field accepts is never refused on save.
  const tooLong = editing && [...draft.trim()].length > MAX_CHARS

  return (
    <Card
      title={t('reason.title')}
      description={t('reason.description')}
      info={<FigureInfo label={t('reason.title')}>{t('reason.info')}</FigureInfo>}
    >
      {error === null ? null : <ErrorText>{error}</ErrorText>}
      {stored === null ? (
        error === null ? (
          <p role="status" className="text-sm text-sf-text-muted">
            {t('common.loading')}
          </p>
        ) : null
      ) : (
        <>
          {broken === null ? null : (
            <p
              role="status"
              className="mb-2 rounded-lg bg-sf-warn-soft px-3 py-2 text-sm text-sf-accent"
            >
              {t('reason.broken', { date: formatDate(broken) })}
            </p>
          )}
          {editing ? (
            <form
              className="space-y-2"
              onSubmit={(event) => {
                event.preventDefault()
                void act(() => saveReason(portfolioId, instrumentId, draft.trim(), broken !== null))
              }}
            >
              <label className="block text-sm">
                {t('reason.field')}
                <textarea
                  name="reason"
                  autoComplete="off"
                  rows={3}
                  className="mt-1 w-full rounded-lg border border-sf-border bg-sf-surface px-2 py-1"
                  value={draft}
                  onChange={(event) => setDraft(event.target.value)}
                />
              </label>
              <p className="text-sm text-sf-text-muted">
                {tooLong
                  ? t('reason.tooLong', { max: MAX_CHARS })
                  : t('reason.left', { count: [...draft.trim()].length, max: MAX_CHARS })}
              </p>
              <div className="flex flex-wrap gap-2">
                <Button type="submit" disabled={busy || tooLong || draft.trim() === ''}>
                  {t('reason.save')}
                </Button>
                <Button type="button" variant="outline" onClick={() => setDraft(null)}>
                  {t('reason.cancel')}
                </Button>
              </div>
            </form>
          ) : reason === null ? (
            <p className="text-sm text-sf-text-muted">{t('reason.none')}</p>
          ) : (
            <p className="text-sm whitespace-pre-line">{reason}</p>
          )}
          {canWrite ? (
            <div className="mt-3 flex flex-wrap gap-2">
              {editing ? null : (
                <Button type="button" variant="outline" onClick={() => setDraft(reason ?? '')}>
                  {reason === null ? t('reason.write') : t('reason.edit')}
                </Button>
              )}
              {reason === null || editing ? null : (
                <Button
                  type="button"
                  variant="outline"
                  disabled={busy}
                  onClick={() =>
                    void act(() => saveReason(portfolioId, instrumentId, reason, broken === null))
                  }
                >
                  {broken === null ? t('reason.markBroken') : t('reason.restore')}
                </Button>
              )}
              {reason === null || editing || busy ? null : (
                <Button
                  type="button"
                  variant="outline"
                  onClick={() =>
                    void act(async () => {
                      await clearReason(portfolioId, instrumentId)
                      return {
                        instrument_id: instrumentId,
                        reason: null,
                        broken_at: null,
                        updated_at: null,
                      }
                    })
                  }
                >
                  {t('reason.remove')}
                </Button>
              )}
            </div>
          ) : null}
        </>
      )}
    </Card>
  )
}
