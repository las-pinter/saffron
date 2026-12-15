import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { ErrorText, NoticeText } from '@/components/Feedback'
import { Field } from '@/components/Field'
import { Button } from '@/components/ui/button'
import type { StandIn } from '@/lib/book'
import { useErrorMessage } from '@/lib/errors'
import { formatPercent } from '@/lib/format'
import { chooseStandIn, readOdds, type OddsView } from '@/lib/odds'

interface Props {
  portfolioId: number
  instrumentId: number
  /** The stand-in the instrument view last reported. */
  standIn: StandIn | null
  canWrite: boolean
}

/** Rolling-period odds over stored closes, and the stand-in they may rest on. */
export function DataOddsSection({ portfolioId, instrumentId, standIn: initial, canWrite }: Props) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const [view, setView] = useState<OddsView | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [standIn, setStandIn] = useState<StandIn | null>(initial)
  const [symbol, setSymbol] = useState(initial?.symbol ?? '')
  const [busy, setBusy] = useState(false)
  const [saved, setSaved] = useState(false)

  useEffect(() => {
    let live = true
    readOdds(portfolioId, instrumentId)
      .then((odds) => {
        if (!live) return
        setView(odds)
        setError(null)
      })
      .catch((failure: unknown) => {
        if (live) setError(messageOf(failure))
      })
    return () => {
      live = false
    }
  }, [portfolioId, instrumentId, messageOf])

  async function apply(next: string | null) {
    setBusy(true)
    setError(null)
    setSaved(false)
    try {
      const instrument = await chooseStandIn(instrumentId, next)
      setStandIn(instrument.stand_in)
      setSymbol(instrument.stand_in?.symbol ?? '')
      setSaved(true)
      setView(await readOdds(portfolioId, instrumentId))
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Card title={t('holding.odds.title')} description={t('holding.odds.description')}>
      {view === null ? (
        error === null ? (
          <p role="status" className="text-sm text-sf-text-muted">
            {t('common.loading')}
          </p>
        ) : null
      ) : (
        <div className="space-y-4">
          {view.horizons.map((horizon) => (
            <section
              key={horizon.years}
              className="border-t border-sf-divider pt-3 first:border-t-0 first:pt-0"
              aria-label={t('holding.odds.horizon', { count: horizon.years })}
            >
              <h3 className="font-heading text-base font-semibold">
                {t('holding.odds.horizon', { count: horizon.years })}
              </h3>
              {horizon.source === 'none' ? (
                <p className="mt-1 text-sm text-sf-text-muted">{t('holding.odds.notEnough')}</p>
              ) : (
                <dl className="mt-1 grid grid-cols-2 gap-x-4 gap-y-1 text-sm sm:grid-cols-3">
                  <div>
                    <dt className="text-sf-text-muted">{t('holding.odds.periods')}</dt>
                    <dd>{horizon.periods}</dd>
                  </div>
                  <div>
                    <dt className="text-sf-text-muted">{t('holding.odds.positive')}</dt>
                    <dd>{formatPercent(horizon.positive_percent)}</dd>
                  </div>
                  <div>
                    <dt className="text-sf-text-muted">{t('holding.odds.beat')}</dt>
                    <dd>
                      {horizon.beat
                        ? t('holding.odds.beatValue', {
                            percent: formatPercent(horizon.beat.percent),
                            periods: horizon.beat.periods,
                          })
                        : '—'}
                    </dd>
                  </div>
                  <div>
                    <dt className="text-sf-text-muted">{t('holding.odds.fell')}</dt>
                    <dd>{formatPercent(horizon.fell_percent)}</dd>
                  </div>
                  <div>
                    <dt className="text-sf-text-muted">{t('holding.odds.returns')}</dt>
                    <dd>
                      {[
                        formatPercent(horizon.best_percent),
                        formatPercent(horizon.median_percent),
                        formatPercent(horizon.worst_percent),
                      ].join(' / ')}
                    </dd>
                  </div>
                </dl>
              )}
              {horizon.source === 'stand_in' && horizon.stand_in ? (
                <p className="mt-2 text-xs text-sf-text-muted">
                  {t('holding.odds.basedOn', { symbol: horizon.stand_in.symbol })}
                </p>
              ) : null}
            </section>
          ))}
          {view.benchmark === null ? null : (
            <p className="text-xs text-sf-text-muted">
              {t('holding.odds.benchmark', { name: view.benchmark })}
            </p>
          )}
        </div>
      )}
      {canWrite ? (
        <div className="mt-4 space-y-2 border-t border-sf-divider pt-4">
          <p className="text-sm text-sf-text-muted">{t('holding.odds.standInHint')}</p>
          <div className="flex flex-wrap items-end gap-2">
            <Field
              label={t('holding.odds.standIn')}
              name="stand_in"
              value={symbol}
              autoComplete="off"
              spellCheck={false}
              onChange={(event) => setSymbol(event.target.value)}
            />
            <Button
              type="button"
              disabled={busy || symbol.trim() === ''}
              onClick={() => void apply(symbol.trim())}
            >
              {busy ? t('holding.odds.saving') : t('holding.odds.save')}
            </Button>
            <Button type="button" variant="ghost" disabled={busy} onClick={() => void apply(null)}>
              {t('holding.odds.default')}
            </Button>
          </div>
          {standIn ? (
            <p className="text-xs text-sf-text-muted">
              {t('holding.odds.current', {
                symbol: standIn.symbol,
                state: standIn.chosen ? t('holding.odds.chosen') : t('holding.odds.isDefault'),
              })}
            </p>
          ) : null}
          {saved ? <NoticeText>{t('holding.odds.saved')}</NoticeText> : null}
        </div>
      ) : null}
      {error ? <ErrorText>{error}</ErrorText> : null}
    </Card>
  )
}
