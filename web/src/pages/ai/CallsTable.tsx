import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { CallTag } from '@/components/CallTag'
import { formatDate, formatInstantDay, formatPercent, formatPoints } from '@/lib/format'
import { newestScore, type AiCall, type CallScore } from '@/lib/ai'

type Filter = 'all' | 'holdings' | 'ideas'

interface Props {
  calls: AiCall[]
  /** The instruments the portfolio holds now, so the filters can tell them apart. */
  held: Set<number>
}

/** The newest call of each instrument, with the move since it was made. */
export function CallsTable({ calls, held }: Props) {
  const { t } = useTranslation()
  const [filter, setFilter] = useState<Filter>('all')
  // One row per instrument: the newest call, as the design's calls table shows.
  const newest = [...calls]
    .sort((a, b) => b.called_at.localeCompare(a.called_at))
    .filter(
      (call, index, all) =>
        all.findIndex((other) => other.instrument_id === call.instrument_id) === index,
    )
  const shown = newest.filter((call) =>
    filter === 'all'
      ? true
      : filter === 'holdings'
        ? held.has(call.instrument_id)
        : !held.has(call.instrument_id),
  )
  const filters: Filter[] = ['all', 'holdings', 'ideas']

  return (
    <section
      aria-labelledby="calls-title"
      className="rounded-2xl border border-border bg-sf-surface p-5 sm:p-6"
    >
      <div className="flex flex-wrap items-baseline justify-between gap-3">
        <h2 id="calls-title" className="font-heading text-lg font-semibold tracking-tight">
          {t('aiDesk.calls.title')}
        </h2>
        <div role="group" aria-label={t('aiDesk.calls.filter')} className="flex gap-1.5">
          {filters.map((option) => (
            <button
              key={option}
              type="button"
              aria-pressed={filter === option}
              onClick={() => setFilter(option)}
              className={
                filter === option
                  ? 'min-h-11 rounded-lg bg-sf-accent px-3 py-1 text-xs font-semibold text-sf-on-accent'
                  : 'min-h-11 rounded-lg border border-border px-3 py-1 text-xs'
              }
            >
              {t(`aiDesk.calls.${option}`)}
            </button>
          ))}
        </div>
      </div>
      {shown.length === 0 ? (
        <p className="mt-4 text-sm text-sf-text-muted">{t('aiDesk.calls.empty')}</p>
      ) : (
        <div className="mt-3 overflow-x-auto">
          <table className="w-full min-w-[560px] text-sm">
            <thead>
              <tr className="text-left text-xs text-sf-text-muted">
                <th scope="col" className="border-b border-border px-2 py-2 font-medium">
                  {t('aiDesk.calls.instrument')}
                </th>
                <th scope="col" className="border-b border-border px-2 py-2 font-medium">
                  {t('aiDesk.calls.call')}
                </th>
                <th scope="col" className="border-b border-border px-2 py-2 font-medium">
                  {t('aiDesk.calls.confidence')}
                </th>
                <th scope="col" className="border-b border-border px-2 py-2 font-medium">
                  {t('aiDesk.calls.made')}
                </th>
                <th scope="col" className="border-b border-border px-2 py-2 text-right font-medium">
                  {t('aiDesk.calls.since')}
                </th>
              </tr>
            </thead>
            <tbody>
              {shown.map((call) => {
                const score = newestScore(call)
                return (
                  <tr key={call.id} className="border-b border-sf-divider last:border-0">
                    <td className="px-2 py-3 font-semibold">
                      <Link to={`/holdings/${call.instrument_id}`} className="hover:text-sf-accent">
                        {call.instrument_name}
                      </Link>
                    </td>
                    <td className="px-2 py-3">
                      <CallTag direction={call.direction} />
                    </td>
                    <td className="px-2 py-3">{t(`aiDesk.confidence.${call.confidence}`)}</td>
                    <td className="px-2 py-3 text-sf-text-secondary">
                      {formatInstantDay(call.called_at)}
                    </td>
                    <td className="px-2 py-3 text-right">
                      {score === null ? (
                        <span className="text-sf-text-muted">{t('aiDesk.calls.unscored')}</span>
                      ) : (
                        <SinceCall score={score} />
                      )}
                    </td>
                  </tr>
                )
              })}
            </tbody>
          </table>
        </div>
      )}
      <p className="mt-3 text-xs text-sf-text-muted">{t('aiDesk.opinion')}</p>
    </section>
  )
}

interface SinceProps {
  score: CallScore
}

/** The instrument's move since the call, marked right or wrong against its benchmark. */
function SinceCall({ score }: SinceProps) {
  const { t } = useTranslation()
  const number = Number(score.instrument_percent)
  const tone =
    !Number.isFinite(number) || number === 0
      ? 'text-sf-text-muted'
      : number > 0
        ? 'text-sf-gain'
        : 'text-sf-loss'
  const arrow = Number.isFinite(number) && number !== 0 ? (number > 0 ? '▲ ' : '▼ ') : ''
  return (
    <span>
      <span className={`block font-semibold ${tone}`}>
        {score.correct ? '✓ ' : '✗ '}
        {arrow}
        {formatPercent(score.instrument_percent, 1)}
      </span>
      <span className="block text-xs text-sf-text-muted">
        {t('aiDesk.track.after', { count: score.months })} ·{' '}
        {t('aiDesk.calls.vsBenchmark', { difference: formatPoints(score.difference) })} ·{' '}
        {t('aiDesk.calls.asOf', { date: formatDate(score.as_of) })}
        <span className="sr-only">
          {' '}
          · {score.correct ? t('aiDesk.calls.right') : t('aiDesk.calls.wrong')}
        </span>
      </span>
    </span>
  )
}
