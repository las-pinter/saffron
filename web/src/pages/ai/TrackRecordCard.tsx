import { useTranslation } from 'react-i18next'
import { formatShare } from '@/lib/format'
import type { CalibrationBand, CallScore, TrackRecord } from '@/lib/ai'

const HORIZONS = [1, 3, 12]

interface Horizon {
  months: number
  scored: number
  correct: number
}

/** The hit rate of each horizon and of each confidence band over the stored calls. */
export function TrackRecordCard({ track }: { track: TrackRecord | null }) {
  const { t } = useTranslation()
  const scores: CallScore[] = (track?.calls ?? []).flatMap((call) => call.scores)
  const horizons: Horizon[] = HORIZONS.map((months) => {
    const at = scores.filter((score) => score.months === months)
    return {
      months,
      scored: at.length,
      correct: at.filter((score) => score.correct).length,
    }
  })
  const bands: CalibrationBand[] = track?.calibration ?? []
  const calls = track?.calls ?? []
  const benchmarks = new Set(calls.map((call) => call.benchmark_name))
  const benchmark = benchmarks.size === 1 ? calls[0]?.benchmark_name : undefined

  return (
    <section
      aria-labelledby="track-title"
      className="rounded-2xl border border-border bg-sf-surface p-5 sm:p-6"
    >
      <h2 id="track-title" className="font-heading text-lg font-semibold tracking-tight">
        {t('aiDesk.track.title')}
      </h2>
      {calls.length === 0 ? null : (
        <p className="mt-1 text-xs text-sf-text-muted">
          {benchmark === undefined
            ? t('aiDesk.track.summaryAny')
            : t('aiDesk.track.summary', { benchmark })}
        </p>
      )}
      {scores.length === 0 ? (
        <p className="mt-4 text-sm text-sf-text-muted">{t('aiDesk.track.empty')}</p>
      ) : (
        <dl className="mt-4 grid grid-cols-3 gap-3 text-center">
          {horizons.map((horizon) => (
            <div key={horizon.months} className="rounded-xl bg-sf-surface-sunken px-2 py-3">
              <dt className="text-xs text-sf-text-muted">
                {t('aiDesk.track.after', { count: horizon.months })}
              </dt>
              <dd className="mt-1 font-heading text-2xl font-semibold">{hitRate(horizon)}</dd>
              <dd className="text-xs text-sf-text-muted">
                {horizon.scored === 0
                  ? ''
                  : t('aiDesk.track.horizonScored', {
                      count: horizon.scored,
                      right: horizon.correct,
                    })}
              </dd>
            </div>
          ))}
        </dl>
      )}
      {calls.length === 0 ? null : (
        <p className="mt-2 text-xs text-sf-text-muted">
          {t('aiDesk.track.window', { count: calls.length })}
        </p>
      )}
      <h3 className="mt-5 text-sm font-semibold">{t('aiDesk.track.confidenceTitle')}</h3>
      <ul className="mt-3 space-y-3">
        {bands.map((band) => {
          const width = band.hit_percent === null ? 0 : Math.min(100, Number(band.hit_percent))
          return (
            <li key={band.confidence}>
              <div className="flex justify-between text-xs">
                <span>
                  {t('aiDesk.track.band', { band: t(`aiDesk.confidence.${band.confidence}`) })}
                </span>
                <span>
                  {band.hit_percent === null || band.scored === 0
                    ? t('aiDesk.track.bandNone')
                    : t('aiDesk.track.bandScored', {
                        count: band.scored,
                        hit: formatShare(band.hit_percent),
                      })}
                </span>
              </div>
              <div className="mt-1 h-1.5 rounded-full bg-sf-divider" aria-hidden="true">
                <div
                  className="h-1.5 rounded-full bg-sf-accent-strong"
                  style={{ width: `${width}%` }}
                />
              </div>
            </li>
          )
        })}
      </ul>
    </section>
  )
}

function hitRate(horizon: Horizon): string {
  if (horizon.scored === 0) return '—'
  return formatShare(String((horizon.correct / horizon.scored) * 100), 0)
}
