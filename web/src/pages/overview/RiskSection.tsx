import { useCallback, useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { FigureInfo } from '@/components/FigureInfo'
import { ErrorText } from '@/components/Feedback'
import { useErrorMessage } from '@/lib/errors'
import { formatPointGap, formatShare } from '@/lib/format'
import type { Risk, RiskFigure } from '@/lib/risk'
import { readRisk } from '@/lib/risk'

/** The pill of each colour; a level the API does not name reads muted. */
const TONE: Record<string, string> = {
  green: 'bg-sf-gain-soft text-sf-gain',
  amber: 'bg-sf-warn-soft text-sf-accent',
  red: 'bg-sf-loss-soft text-sf-loss',
}
/** No figure measures in this unit: percentage points, rather than a share. */
const POINTS: string = 'percentage_points'
/** The places the API decides a figure's colour at, so the number shown and the
 * colour can never disagree. Trailing zeros do not show. */
const PLACES = 4

/** `text` as the figure's own unit shows it. */
function inUnit(text: string, unit: string): string {
  return unit === POINTS ? formatPointGap(text, PLACES) : formatShare(text, PLACES)
}

/** One figure: its name and note, its value, and its colour. */
function Row({ figure }: { figure: RiskFigure }) {
  const { t } = useTranslation()
  const name = t(`risk.figure.${figure.key}`, { defaultValue: figure.key })
  const value = figure.value === null ? null : inUnit(figure.value, figure.unit)

  return (
    <li className="flex flex-wrap items-center justify-between gap-2 py-2">
      <span className="flex items-center gap-2">
        <span className="text-sm">{name}</span>
        <FigureInfo label={name}>
          <p>{t(`risk.about.${figure.key}`, { defaultValue: name })}</p>
          <p className="mt-1">
            {t('risk.lines', {
              amber: inUnit(figure.amber, figure.unit),
              red: inUnit(figure.red, figure.unit),
            })}
          </p>
          <p className="mt-1">{t(figure.custom ? 'risk.custom' : 'risk.default', {})}</p>
          {value === null ? <p className="mt-1">{t('risk.noValue')}</p> : null}
        </FigureInfo>
      </span>
      <span className="flex items-center gap-2">
        <strong className="text-sm">{value ?? '—'}</strong>
        <span
          className={`rounded-full px-2 py-0.5 text-xs ${TONE[figure.level] ?? 'bg-sf-surface-sunken text-sf-text-muted'}`}
        >
          {t(`risk.level.${figure.level}`, { defaultValue: t('risk.level.unknown') })}
        </span>
      </span>
    </li>
  )
}

/** The risk figures of one portfolio. */
export function RiskSection({ portfolioId }: { portfolioId: number }) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const [risk, setRisk] = useState<Risk | null>(null)
  const [error, setError] = useState<string | null>(null)

  const apply = useCallback((next: Risk) => {
    setRisk(next)
    setError(null)
  }, [])

  useEffect(() => {
    let live = true
    readRisk(portfolioId)
      .then((next) => {
        if (live) apply(next)
      })
      .catch((failure: unknown) => {
        if (live) setError(messageOf(failure))
      })
    return () => {
      live = false
    }
  }, [portfolioId, apply, messageOf])

  return (
    <Card title={t('risk.title')} description={t('risk.description')}>
      {error === null ? null : <ErrorText>{error}</ErrorText>}
      {risk === null ? (
        error === null ? (
          <p role="status" className="text-sm text-sf-text-muted">
            {t('common.loading')}
          </p>
        ) : null
      ) : risk.figures.length === 0 ? (
        <p className="text-sm text-sf-text-muted">{t('risk.empty')}</p>
      ) : (
        <ul className="divide-y divide-sf-divider">
          {risk.figures.map((figure) => (
            <Row key={figure.key} figure={figure} />
          ))}
        </ul>
      )}
    </Card>
  )
}
