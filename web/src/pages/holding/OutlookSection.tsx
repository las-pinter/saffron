import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { ErrorText } from '@/components/Feedback'
import { Button } from '@/components/ui/button'
import { useErrorMessage } from '@/lib/errors'
import { formatMoney } from '@/lib/book'
import { formatDate, formatPercent, formatShare, todayIso } from '@/lib/format'
import {
  readOutlook,
  requestOutlook,
  type Brier,
  type HorizonScore,
  type Outlook,
} from '@/lib/outlook'

interface Props {
  portfolioId: number
  instrumentId: number
  /** A viewer reads a stored outlook but cannot spend an AI request. */
  canWrite: boolean
}

/** The model's outlook for one instrument: risks, scenarios, and its odds. */
export function OutlookSection({ portfolioId, instrumentId, canWrite }: Props) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  // `undefined` until the read answers, `null` when none was asked for.
  const [outlook, setOutlook] = useState<Outlook | null | undefined>(undefined)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    let live = true
    readOutlook(portfolioId, instrumentId)
      .then((stored) => {
        if (!live) return
        setOutlook(stored)
        setError(null)
      })
      .catch((failure: unknown) => {
        // A failed read is an error only: it must not claim there is no
        // outlook, and it must not offer to ask for one.
        if (live) setError(messageOf(failure))
      })
    return () => {
      live = false
    }
  }, [portfolioId, instrumentId, messageOf])

  async function ask() {
    setBusy(true)
    setError(null)
    try {
      setOutlook(await requestOutlook(portfolioId, instrumentId))
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Card title={t('holding.outlook.title')} description={t('holding.outlook.description')}>
      {outlook === undefined ? (
        error === null ? (
          <p role="status" className="text-sm text-sf-text-muted">
            {t('common.loading')}
          </p>
        ) : null
      ) : outlook === null ? (
        canWrite ? (
          <div className="space-y-3">
            <p className="text-sm text-sf-text-muted">{t('holding.outlook.empty')}</p>
            <Button type="button" disabled={busy} onClick={() => void ask()}>
              {busy ? t('holding.outlook.asking') : t('holding.outlook.ask')}
            </Button>
          </div>
        ) : (
          <p className="text-sm text-sf-text-muted">{t('holding.outlook.noneYet')}</p>
        )
      ) : (
        <div className="space-y-4">
          <p className="text-xs text-sf-text-muted">
            {t('holding.outlook.asked', {
              date: formatDate(outlook.asked_on),
              model: outlook.model,
            })}{' '}
            ·{' '}
            {t('holding.outlook.priceDay', {
              price: formatMoney(outlook.price, outlook.currency),
              date: formatDate(outlook.price_date),
            })}
          </p>
          <p className="font-semibold text-sf-text-secondary">{t('holding.outlook.speculation')}</p>
          <div className="grid gap-3 sm:grid-cols-3">
            {(['bull', 'base', 'bear'] as const).map((name) => (
              <div key={name} className="rounded-lg border border-sf-divider p-3">
                <h3 className="text-sm font-semibold">{t(`holding.outlook.scenario.${name}`)}</h3>
                <p className="mt-1 text-sm leading-relaxed">{outlook[name]}</p>
              </div>
            ))}
          </div>
          <section aria-label={t('holding.outlook.risks')}>
            <h3 className="text-sm font-semibold">{t('holding.outlook.risks')}</h3>
            <ul className="mt-1 list-disc space-y-1 pl-5 text-sm leading-relaxed">
              {outlook.risks.map((risk, index) => (
                <li key={index}>{risk}</li>
              ))}
            </ul>
          </section>
          <section aria-label={t('holding.outlook.chances')}>
            <h3 className="text-sm font-semibold">{t('holding.outlook.chances')}</h3>
            <ul className="mt-2 space-y-3">
              {outlook.horizons.map((horizon) => (
                <li key={horizon.years} className="rounded-lg border border-sf-divider p-3">
                  <h4 className="text-sm font-semibold">
                    {t('holding.outlook.horizon', { count: horizon.years })}
                  </h4>
                  <dl className="mt-1 grid grid-cols-2 gap-x-4 gap-y-1 text-sm sm:grid-cols-3">
                    <div>
                      <dt className="text-sf-text-muted">{t('holding.outlook.positive')}</dt>
                      <dd>{percentText(horizon.positive)}</dd>
                    </div>
                    <div>
                      <dt className="text-sf-text-muted">{t('holding.outlook.beats')}</dt>
                      <dd>{percentText(horizon.beats_benchmark)}</dd>
                    </div>
                    <div>
                      <dt className="text-sf-text-muted">{t('holding.outlook.falls')}</dt>
                      <dd>{percentText(horizon.falls_20)}</dd>
                    </div>
                  </dl>
                  <HorizonResult score={horizon.score} />
                </li>
              ))}
            </ul>
            {outlook.stand_in_symbol === null ? null : (
              <p className="mt-2 text-xs text-sf-text-muted">
                {t('holding.outlook.standIn', { symbol: outlook.stand_in_symbol })}
              </p>
            )}
          </section>
          {canWrite ? (
            <div className="border-t border-sf-divider pt-4">
              <Button
                type="button"
                variant="ghost"
                disabled={busy || outlook.asked_on === todayIso()}
                onClick={() => void ask()}
              >
                {busy ? t('holding.outlook.asking') : t('holding.outlook.askAgain')}
              </Button>
              {outlook.asked_on === todayIso() ? (
                <p className="mt-1 text-xs text-sf-text-muted">{t('holding.outlook.todayLimit')}</p>
              ) : null}
            </div>
          ) : null}
          <p className="text-xs text-sf-text-muted">{t('holding.outlook.notAForecast')}</p>
        </div>
      )}
      {error ? <ErrorText>{error}</ErrorText> : null}
    </Card>
  )
}

/** A passed horizon's score, or the unscored note. */
function HorizonResult({ score }: { score: HorizonScore | null }) {
  const { t } = useTranslation()
  if (score === null) {
    return <p className="mt-2 text-xs text-sf-text-muted">{t('holding.outlook.unscored')}</p>
  }
  return (
    <div className="mt-2 space-y-1 text-xs text-sf-text-muted">
      <p>
        {t('holding.outlook.result', {
          instrument: formatPercent(score.instrument_percent),
          benchmark: formatPercent(score.benchmark_percent),
          date: formatDate(score.as_of),
        })}
      </p>
      <p>{t('holding.outlook.aiScore', brierValues(score.ai))}</p>
      {score.data === null ? (
        <p>{t('holding.outlook.noDataScore')}</p>
      ) : (
        <p>{t('holding.outlook.dataScore', brierValues(score.data))}</p>
      )}
    </div>
  )
}

/** The three Brier numbers, rounded for display. */
function brierValues(brier: Brier): { positive: string; beats: string; falls: string } {
  return {
    positive: brier.positive.toFixed(3),
    beats: brier.beats_benchmark.toFixed(3),
    falls: brier.falls_20.toFixed(3),
  }
}

/** A 0..1 chance as a whole percent. */
function percentText(chance: number): string {
  return formatShare(String(chance * 100), 0)
}
