import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { ErrorText } from '@/components/Feedback'
import { CallTag } from '@/components/CallTag'
import { ConfidenceBar } from '@/components/ConfidenceBar'
import { formatMoney } from '@/lib/book'
import { formatDate, formatInstantDay, formatPercent, formatPoints } from '@/lib/format'
import { makeCall, newestScore, readTrackRecord, type AiCall } from '@/lib/ai'

interface Props {
  portfolioId: number
  instrumentId: number
  /** A viewer reads the calls but cannot spend an AI request. */
  canWrite: boolean
}

/** The instrument's newest call, the way to ask for one, and the earlier calls. */
export function AiSection({ portfolioId, instrumentId, canWrite }: Props) {
  const { t } = useTranslation()
  const [calls, setCalls] = useState<AiCall[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [requesting, setRequesting] = useState(false)
  // A read that started before a fresh call must not overwrite it.
  const newestRead = useRef(0)

  useEffect(() => {
    let live = true
    const generation = ++newestRead.current
    readTrackRecord(portfolioId)
      .then((track) => {
        if (!live || newestRead.current !== generation) return
        setCalls(track.calls.filter((call) => call.instrument_id === instrumentId))
        setError(null)
      })
      .catch((failure: unknown) => {
        if (live) setError(failure instanceof Error ? failure.message : String(failure))
      })
    return () => {
      live = false
    }
  }, [portfolioId, instrumentId])

  async function request() {
    setRequesting(true)
    setError(null)
    try {
      const call = await makeCall(portfolioId, instrumentId)
      newestRead.current += 1
      setCalls((all) => [call, ...(all ?? []).filter((entry) => entry.id !== call.id)])
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure))
    } finally {
      setRequesting(false)
    }
  }

  const [latest, ...earlier] = calls ?? []

  return (
    <div className="space-y-6">
      {latest === undefined ? null : (
        <section
          aria-labelledby="ai-view-title"
          className="rounded-2xl bg-sf-ai-surface p-5 text-sf-ai-text sm:p-6"
        >
          <p className="text-xs text-sf-ai-text-muted">
            {t('holding.ai.title')} · {formatInstantDay(latest.called_at)} · {latest.model}
          </p>
          <h2 id="ai-view-title" className="mt-1 font-heading text-3xl font-semibold">
            {t(`aiDesk.direction.${latest.direction}`)}
          </h2>
          <p className="mt-1 text-xs text-sf-ai-text-muted">
            {t('holding.ai.priceDay', {
              price: formatMoney(latest.price, latest.currency),
              date: formatDate(latest.price_date),
            })}
          </p>
          <div className="mt-3">
            <ConfidenceBar confidence={latest.confidence} />
          </div>
          {canWrite ? (
            <RequestButton requesting={requesting} onClick={() => void request()} />
          ) : null}
          <h3 className="mt-4 text-sm font-semibold">{t('holding.ai.reasons')}</h3>
          <ul className="mt-1 list-disc space-y-1 pl-5 text-sm leading-relaxed">
            {latest.reasons.map((reason, index) => (
              <li key={index}>{reason}</li>
            ))}
          </ul>
          <p className="mt-3 text-sm text-sf-ai-text-muted">
            {t('holding.ai.wouldChange')}{' '}
            <span className="text-sf-ai-text">{latest.invalidation}</span>
          </p>
          <details className="mt-3 text-sm text-sf-ai-text-muted">
            <summary className="cursor-pointer text-sf-ai-text">{t('holding.ai.dataUsed')}</summary>
            <ul className="mt-2 list-disc space-y-1 pl-5">
              {latest.data_used.map((item, index) => (
                <li key={index}>{item}</li>
              ))}
            </ul>
          </details>
          <p className="mt-3 text-xs text-sf-ai-text-muted">{t('aiDesk.opinion')}</p>
        </section>
      )}
      {latest === undefined && calls !== null && canWrite ? (
        <section className="rounded-2xl border border-border bg-sf-surface p-5 sm:p-6">
          <p className="text-sm text-sf-text-muted">{t('holding.ai.empty')}</p>
          <RequestButton requesting={requesting} onClick={() => void request()} />
        </section>
      ) : null}
      {error === null ? null : <ErrorText>{error}</ErrorText>}
      {earlier.length === 0 ? null : (
        <section className="rounded-2xl border border-border bg-sf-surface p-5 sm:p-6">
          <h2 className="font-heading text-lg font-semibold tracking-tight">
            {t('holding.ai.earlier')}
          </h2>
          <ul className="mt-3 space-y-2 text-sm">
            {earlier.map((call) => {
              const score = newestScore(call)
              return (
                <li
                  key={call.id}
                  className="flex flex-wrap items-baseline justify-between gap-2 border-t border-sf-divider pt-2 first:border-0 first:pt-0"
                >
                  <span className="flex items-center gap-2">
                    <CallTag direction={call.direction} />
                    <span>{t(`aiDesk.confidence.${call.confidence}`)}</span>
                    <span className="text-sf-text-muted">{formatInstantDay(call.called_at)}</span>
                  </span>
                  <Outcome score={score} />
                </li>
              )
            })}
          </ul>
        </section>
      )}
    </div>
  )
}

function RequestButton({ requesting, onClick }: { requesting: boolean; onClick: () => void }) {
  const { t } = useTranslation()
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={requesting}
      className="mt-3 min-h-11 rounded-lg border border-sf-accent px-4 py-2 text-sm font-semibold text-sf-accent disabled:opacity-60"
    >
      {requesting ? t('holding.ai.requesting') : t('holding.ai.request')}
    </button>
  )
}

function Outcome({ score }: { score: ReturnType<typeof newestScore> }) {
  const { t } = useTranslation()
  if (score === null) {
    return <span className="text-xs text-sf-text-muted">{t('holding.ai.pending')}</span>
  }
  const number = Number(score.instrument_percent)
  const tone =
    !Number.isFinite(number) || number === 0
      ? 'text-sf-text-muted'
      : number > 0
        ? 'text-sf-gain'
        : 'text-sf-loss'
  return (
    <span className="text-right">
      <span className={`block text-sm font-semibold ${tone}`}>
        {score.correct ? t('holding.ai.right') : t('holding.ai.wrong')} ·{' '}
        {t('holding.ai.scored', {
          difference: formatPercent(score.instrument_percent, 1),
          count: score.months,
        })}
      </span>
      <span className="block text-xs text-sf-text-muted">
        {t('aiDesk.calls.vsBenchmark', { difference: formatPoints(score.difference) })} ·{' '}
        {t('aiDesk.calls.asOf', { date: formatDate(score.as_of) })}
      </span>
    </span>
  )
}
