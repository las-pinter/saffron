/** One candidate in detail: its metrics, the day's AI note, and the watchlist. */

import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { ErrorText, NoticeText } from '@/components/Feedback'
import { Button } from '@/components/ui/button'
import type { DiscoverCandidate } from '@/lib/discover'
import {
  formatDate,
  formatDrawdown,
  formatPercent,
  formatScore,
  formatShare,
  formatTime,
} from '@/lib/format'
import { label } from './labels'

interface Props {
  candidate: DiscoverCandidate | null
  reviewDay: string | null
  canWrite: boolean
  busy: boolean
  error: string | null
  notice: string | null
  onToggle: (candidate: DiscoverCandidate) => void
}

/** The right column of `/discover`. */
export function CandidatePanel({
  candidate,
  reviewDay,
  canWrite,
  busy,
  error,
  notice,
  onToggle,
}: Props) {
  const { t } = useTranslation()
  // The action feedback lives outside the candidate branch, so an empty table still
  // says what just happened.
  const feedback = (
    <>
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
    </>
  )

  if (candidate === null) {
    return (
      <aside
        aria-label={t('discover.panel.title')}
        className="min-w-0 rounded-2xl border border-border bg-sf-surface p-5 sm:p-6"
      >
        <p className="text-sm text-sf-text-muted">{t('discover.panel.none')}</p>
        {feedback}
      </aside>
    )
  }

  const metrics: Array<[string, string]> = [
    [t('discover.panel.return'), formatPercent(candidate.return_6m)],
    [t('discover.panel.drawdown'), formatDrawdown(candidate.drawdown)],
    [t('discover.panel.fee'), formatShare(candidate.fee_percent)],
    [t('discover.panel.fit'), formatScore(candidate.fit_percent)],
    [t('discover.panel.asOf'), candidate.as_of === null ? '—' : formatDate(candidate.as_of)],
  ]

  return (
    <aside
      aria-label={t('discover.panel.title')}
      className="min-w-0 rounded-2xl border border-border bg-sf-surface p-5 sm:p-6"
    >
      <p className="text-xs text-sf-text-muted">
        {[
          label(t, 'instrumentKind', candidate.kind),
          label(t, 'assetClass', candidate.asset_class),
          label(t, 'region', candidate.region),
        ].join(' · ')}
      </p>
      <h2 className="mt-1 font-heading text-xl font-semibold tracking-tight break-words">
        {candidate.name}
      </h2>
      <dl className="mt-4 space-y-2 text-sm">
        {metrics.map(([caption, value]) => (
          <div key={caption} className="flex items-baseline justify-between gap-3">
            <dt className="text-sf-text-muted">{caption}</dt>
            <dd className="font-medium">{value}</dd>
          </div>
        ))}
      </dl>
      {candidate.note === null ? (
        <p className="mt-4 text-sm text-sf-text-muted">
          {reviewDay === null
            ? t('discover.panel.noReview')
            : t('discover.panel.notTop', { day: formatDate(reviewDay) })}
        </p>
      ) : (
        <section aria-labelledby="note-title" className="mt-4 rounded-xl bg-sf-ai-surface p-4">
          <h3 id="note-title" className="text-xs font-semibold text-sf-ai-text-muted">
            {t('discover.panel.note', {
              day: reviewDay === null ? '' : formatDate(reviewDay),
            })}
          </h3>
          <p className="mt-2 text-sm leading-relaxed break-words text-sf-ai-text">
            {candidate.note}
          </p>
        </section>
      )}
      {candidate.checked_at === null ? null : (
        <p className="mt-3 text-xs text-sf-text-muted">
          {t('discover.panel.scanned', { time: formatTime(candidate.checked_at) })}
        </p>
      )}
      {canWrite ? null : (
        <p className="mt-4 text-xs text-sf-text-muted">{t('discover.panel.viewer')}</p>
      )}
      <div className="mt-4 flex flex-wrap items-center gap-3">
        <Button type="button" disabled={!canWrite || busy} onClick={() => onToggle(candidate)}>
          {candidate.watched ? t('discover.panel.unwatch') : t('discover.panel.watch')}
        </Button>
        <Link
          to={`/holdings/${candidate.instrument_id}`}
          className="inline-flex min-h-11 items-center text-sm text-sf-accent hover:text-sf-accent-on-soft"
        >
          {t('discover.panel.open')}
        </Link>
      </div>
      {feedback}
      <p className="mt-4 text-xs text-sf-text-muted">{t('discover.panel.opinion')}</p>
    </aside>
  )
}
