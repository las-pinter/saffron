import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { ErrorText } from '@/components/Feedback'
import { formatDate, formatTime } from '@/lib/format'
import { runDigest, type Digest } from '@/lib/ai'

interface Props {
  portfolioId: number
  digest: Digest | null
  history: Digest[]
  canRun: boolean
  onRan: () => void
}

/** The latest brief, a way to write one, and the earlier days behind a disclosure. */
export function DigestCard({ portfolioId, digest, history, canRun, onRan }: Props) {
  const { t } = useTranslation()
  const [running, setRunning] = useState(false)
  const [error, setError] = useState<string | null>(null)
  // The newest stored brief is also in the history; the disclosure shows the rest.
  const earlier = digest === null ? history : history.filter((entry) => entry.day !== digest.day)

  async function run() {
    setRunning(true)
    setError(null)
    try {
      await runDigest(portfolioId)
      onRan()
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure))
    } finally {
      setRunning(false)
    }
  }

  return (
    <section className="rounded-2xl border border-border bg-sf-surface p-5 sm:p-7">
      <p className="text-xs text-sf-text-muted">
        {digest === null
          ? t('aiDesk.digest.title')
          : `${t('aiDesk.digest.title')} · ${t('aiDesk.digest.stamp', {
              day: formatDate(digest.day),
              time: formatTime(digest.created_at),
            })}`}
      </p>
      {digest === null ? (
        <p className="mt-2 text-sm text-sf-text-secondary">{t('aiDesk.digest.empty')}</p>
      ) : (
        <div aria-live="polite" className="mt-2 space-y-3 leading-relaxed text-sf-text">
          {digest.text
            .split('\n')
            .filter((line) => line.trim() !== '')
            .map((line, index) => (
              <p key={index}>{line}</p>
            ))}
          <p className="text-xs text-sf-text-muted">
            {t('aiDesk.digest.model', { model: digest.model })} · {t('aiDesk.opinion')}
          </p>
        </div>
      )}
      {canRun ? (
        <button
          type="button"
          onClick={() => void run()}
          disabled={running}
          className="mt-4 min-h-11 rounded-lg bg-sf-accent px-4 py-2 text-sm font-semibold text-sf-on-accent disabled:opacity-60"
        >
          {running ? t('aiDesk.digest.running') : t('aiDesk.digest.run')}
        </button>
      ) : null}
      {error === null ? null : (
        <div className="mt-3">
          <ErrorText>{error}</ErrorText>
        </div>
      )}
      <details className="mt-5 border-t border-sf-divider pt-3 text-sm">
        <summary className="cursor-pointer text-sf-text-secondary">
          {t('aiDesk.digest.previous')}
        </summary>
        {earlier.length === 0 ? (
          <p className="mt-2 text-sf-text-muted">{t('aiDesk.digest.previousEmpty')}</p>
        ) : (
          <ul className="mt-2 space-y-3">
            {earlier.map((entry) => (
              <li key={entry.day}>
                <p className="text-xs text-sf-text-muted">
                  {t('aiDesk.digest.stamp', {
                    day: formatDate(entry.day),
                    time: formatTime(entry.created_at),
                  })}
                </p>
                <p className="mt-1 whitespace-pre-line text-sf-text-secondary">{entry.text}</p>
              </li>
            ))}
          </ul>
        )}
      </details>
    </section>
  )
}
