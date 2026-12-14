import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { ErrorText } from '@/components/Feedback'
import { useErrorMessage } from '@/lib/errors'
import { formatDate, formatShare } from '@/lib/format'
import {
  alertTotal,
  levelCounts,
  movedShares,
  readReviews,
  type Review,
  type ReviewFigure,
} from '@/lib/review'
import { NO_TONE, TONE, inUnit } from './riskFormat'

/** The label namespace of each dimension whose keys have names, as the exposure
 * card reads them; sectors and currencies show their keys. */
const NAMESPACE: Record<string, string | undefined> = {
  asset_class: 'assetClass',
  region: 'region',
}

/** One figure's level as a coloured word. */
function Level({ level }: { level: string }) {
  const { t } = useTranslation()
  return (
    <span className={`rounded-full px-2 py-0.5 text-xs ${TONE[level] ?? NO_TONE}`}>
      {t(`risk.level.${level}`, { defaultValue: t('risk.level.unknown') })}
    </span>
  )
}

/** One figure now, and a week earlier when the review compares. */
function FigureRow({ figure }: { figure: ReviewFigure }) {
  const { t } = useTranslation()
  const shown = (value: string | null) => (value === null ? '—' : inUnit(value, figure.unit))
  return (
    <li className="flex flex-wrap items-center justify-between gap-2 py-2">
      <span className="text-sm">
        {t(`risk.figure.${figure.key}`, { defaultValue: figure.key })}
      </span>
      <span className="flex flex-wrap items-center gap-2">
        <strong className="text-sm">{shown(figure.value)}</strong>
        <Level level={figure.level} />
        {figure.before_level === null ? null : (
          <span className="text-xs text-sf-text-muted">
            {t('review.lastWeek', {
              value: shown(figure.before_value),
              level: t(`risk.level.${figure.before_level}`, {
                defaultValue: t('risk.level.unknown'),
              }),
            })}
          </span>
        )}
      </span>
    </li>
  )
}

/** The newest review in full: figures, moved shares, the week's alerts, and the note. */
function Latest({ review }: { review: Review }) {
  const { t } = useTranslation()
  const moved = movedShares(review)
  const total = alertTotal(review)
  return (
    <div className="space-y-4">
      <h3 className="text-sm font-semibold">
        {t('review.week', { date: formatDate(review.week) })}
      </h3>
      {review.facts.since === null ? (
        <p className="text-sm text-sf-text-muted">{t('review.first')}</p>
      ) : null}
      <ul className="divide-y divide-sf-divider" aria-label={t('review.figures')}>
        {review.facts.figures.map((figure) => (
          <FigureRow key={figure.key} figure={figure} />
        ))}
      </ul>
      {review.facts.since === null ? null : (
        <div>
          <h4 className="text-sm font-semibold">{t('review.moved')}</h4>
          {moved.length === 0 ? (
            <p className="text-sm text-sf-text-muted">{t('review.noMove')}</p>
          ) : (
            <ul className="mt-1 space-y-1 text-sm">
              {moved.map((share) => (
                <li key={`${share.dimension}-${share.key}`}>
                  {t('review.share', {
                    dimension: t(`review.dimension.${share.dimension}`, {
                      defaultValue: share.dimension,
                    }),
                    key: t(`exposure.key.${share.key}`, {
                      defaultValue:
                        NAMESPACE[share.dimension] === undefined
                          ? share.key
                          : t(`${NAMESPACE[share.dimension]}.${share.key}`, {
                              defaultValue: share.key,
                            }),
                    }),
                    percent: formatShare(share.percent),
                    before: formatShare(share.before_percent ?? '0'),
                  })}
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
      <div>
        <h4 className="text-sm font-semibold">{t('review.alerts', { count: total })}</h4>
        {total === 0 ? null : (
          <ul className="mt-1 space-y-1 text-sm">
            {review.facts.alerts.map((count) => (
              <li key={`${count.kind}-${count.grade}`}>
                {t('review.alertCount', {
                  kind: t(`alerts.kind.${count.kind}`, { defaultValue: count.kind }),
                  grade: t(`review.grade.${count.grade}`),
                  count: count.count,
                })}
              </li>
            ))}
          </ul>
        )}
      </div>
      {review.note === null || review.model === null ? (
        <p className="text-sm text-sf-text-muted">{t('review.noNote')}</p>
      ) : (
        <div className="rounded-lg bg-sf-surface-sunken p-3">
          <p className="text-sm whitespace-pre-line">{review.note}</p>
          <p className="mt-2 text-xs text-sf-text-muted">
            {t('review.noteBy', { model: review.model })}
          </p>
        </div>
      )}
    </div>
  )
}

/** The weekly risk review: the newest in full and the earlier ones in a line each. */
export function ReviewSection({ portfolioId }: { portfolioId: number }) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  // Each answer is kept with the portfolio it is for, so a switch never shows
  // the previous portfolio's review, or its error, while the next one loads.
  const [loaded, setLoaded] = useState<{ portfolioId: number; reviews: Review[] } | null>(null)
  const [failed, setFailed] = useState<{ portfolioId: number; message: string } | null>(null)

  useEffect(() => {
    let live = true
    readReviews(portfolioId)
      .then((stored) => {
        if (!live) return
        setLoaded({ portfolioId, reviews: stored })
        setFailed(null)
      })
      .catch((failure: unknown) => {
        if (live) setFailed({ portfolioId, message: messageOf(failure) })
      })
    return () => {
      live = false
    }
  }, [portfolioId, messageOf])

  const reviews = loaded?.portfolioId === portfolioId ? loaded.reviews : null
  const error = failed?.portfolioId === portfolioId ? failed.message : null
  const [latest, ...earlier] = reviews ?? []
  return (
    <Card title={t('review.title')} description={t('review.description')}>
      {error === null ? null : <ErrorText>{error}</ErrorText>}
      {reviews === null ? (
        error === null ? (
          <p role="status" className="text-sm text-sf-text-muted">
            {t('common.loading')}
          </p>
        ) : null
      ) : latest === undefined ? (
        <p className="text-sm text-sf-text-muted">{t('review.empty')}</p>
      ) : (
        <>
          <Latest review={latest} />
          {earlier.length === 0 ? null : (
            <details className="mt-4">
              <summary className="cursor-pointer text-sm font-semibold">
                {t('review.earlier')}
              </summary>
              <ul className="mt-2 space-y-1 text-sm">
                {earlier.map((review) => {
                  const { red, amber } = levelCounts(review)
                  return (
                    <li key={review.week}>
                      {t('review.summary', {
                        date: formatDate(review.week),
                        red,
                        amber,
                        count: alertTotal(review),
                      })}
                    </li>
                  )
                })}
              </ul>
            </details>
          )}
        </>
      )}
    </Card>
  )
}
