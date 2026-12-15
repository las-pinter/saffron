import { useCallback, useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { FigureInfo } from '@/components/FigureInfo'
import { ErrorText } from '@/components/Feedback'
import { Button } from '@/components/ui/button'
import { formatMoney } from '@/lib/book'
import { useErrorMessage } from '@/lib/errors'
import { formatDate, formatPercent } from '@/lib/format'
import type { Replay, Shock, Stress } from '@/lib/stress'
import { readStress, tryShock } from '@/lib/stress'
import { usePortfolio } from '@/portfolio/context'

/** The bucket dimensions a shock may name, in the form's order. */
const KINDS = ['region', 'sector', 'currency'] as const

/** One crisis replayed, with the labels its figures rest on. */
function Scenario({ replay, currency }: { replay: Replay; currency: string }) {
  const { t } = useTranslation()
  const name = t(`stress.scenario.${replay.key}`, { defaultValue: replay.key })

  return (
    <li className="py-2">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <span className="text-sm">
          {name}{' '}
          <span className="text-sf-text-muted">
            {formatDate(replay.from)} – {formatDate(replay.to)}
          </span>
        </span>
        <span className="text-sm">
          <strong>{formatMoney(replay.change, currency)}</strong>{' '}
          <span className="text-sf-text-muted">{formatPercent(replay.percent)}</span>
        </span>
      </div>
      {replay.stand_ins.length === 0 ? null : (
        <p className="mt-1 text-sm text-sf-text-muted">
          {t('stress.standIns', {
            funds: replay.stand_ins.map((use) => `${use.name} (${use.symbol})`).join(', '),
          })}
        </p>
      )}
      {replay.unmeasured.length === 0 ? null : (
        <p className="mt-1 text-sm text-sf-text-muted">
          {t('stress.unmeasured', { names: replay.unmeasured.join(', ') })}
        </p>
      )}
    </li>
  )
}

/** The custom shock form and its last answer. */
function ShockForm({ portfolioId, currency }: { portfolioId: number; currency: string }) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const [kind, setKind] = useState<string>(KINDS[0])
  const [key, setKey] = useState('')
  const [shock, setShock] = useState('-20')
  const [asking, setAsking] = useState(false)
  const [answer, setAnswer] = useState<Shock | null>(null)
  const [error, setError] = useState<string | null>(null)

  async function ask(event: React.FormEvent) {
    event.preventDefault()
    setAsking(true)
    setError(null)
    try {
      setAnswer(await tryShock(portfolioId, kind, key.trim(), shock.trim()))
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setAsking(false)
    }
  }

  return (
    <form className="mt-4 space-y-3" onSubmit={(event) => void ask(event)}>
      <p className="text-sm font-semibold">{t('stress.shockTitle')}</p>
      <div className="flex flex-wrap items-end gap-3">
        <label className="flex flex-col gap-1 text-sm">
          {t('stress.kind')}
          <select
            name="kind"
            className="rounded-lg border border-sf-border bg-sf-surface px-2 py-1"
            value={kind}
            onChange={(event) => setKind(event.target.value)}
          >
            {KINDS.map((value) => (
              <option key={value} value={value}>
                {t(`stress.kinds.${value}`)}
              </option>
            ))}
          </select>
        </label>
        <label className="flex flex-col gap-1 text-sm">
          {t('stress.bucket')}
          <input
            name="bucket"
            autoComplete="off"
            className="rounded-lg border border-sf-border bg-sf-surface px-2 py-1"
            value={key}
            onChange={(event) => setKey(event.target.value)}
            placeholder="USD"
          />
        </label>
        <label className="flex flex-col gap-1 text-sm">
          {t('stress.change')}
          <input
            name="shock"
            autoComplete="off"
            className="w-24 rounded-lg border border-sf-border bg-sf-surface px-2 py-1"
            value={shock}
            onChange={(event) => setShock(event.target.value)}
            inputMode="decimal"
          />
        </label>
        <Button type="submit" variant="outline" disabled={asking}>
          {asking ? t('stress.asking') : t('stress.ask')}
        </Button>
      </div>
      <p className="text-sm text-sf-text-muted">{t('stress.bucketHint')}</p>
      {error === null ? null : <ErrorText>{error}</ErrorText>}
      {answer === null ? null : answer.known ? (
        <p role="status" className="text-sm">
          {t('stress.answer', {
            key: answer.key,
            shock: formatPercent(answer.shock),
            exposed: formatMoney(answer.exposed, currency),
            share: formatPercent(answer.exposed_percent),
            change: formatMoney(answer.change, currency),
            percent: formatPercent(answer.percent),
          })}
        </p>
      ) : (
        <p role="status" className="text-sm text-sf-text-muted">
          {t('stress.unknownBucket')}
        </p>
      )}
    </form>
  )
}

/** What three past crises and a custom shock would cost the portfolio. */
export function StressSection({ portfolioId }: { portfolioId: number }) {
  const { t } = useTranslation()
  const { selected } = usePortfolio()
  const messageOf = useErrorMessage()
  const [stress, setStress] = useState<Stress | null>(null)
  const [error, setError] = useState<string | null>(null)
  const editable = selected !== null && selected.role !== 'viewer'

  const apply = useCallback((next: Stress) => {
    setStress(next)
    setError(null)
  }, [])

  useEffect(() => {
    let live = true
    readStress(portfolioId)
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
    <Card
      title={t('stress.title')}
      description={t('stress.description')}
      info={<FigureInfo label={t('stress.title')}>{t('stress.info')}</FigureInfo>}
    >
      {error === null ? null : <ErrorText>{error}</ErrorText>}
      {stress === null ? (
        error === null ? (
          <p role="status" className="text-sm text-sf-text-muted">
            {t('common.loading')}
          </p>
        ) : null
      ) : (
        <>
          <ul className="divide-y divide-sf-divider">
            {stress.replays.map((replay) => (
              <Scenario key={replay.key} replay={replay} currency={stress.base_currency} />
            ))}
          </ul>
          {editable ? (
            <ShockForm portfolioId={portfolioId} currency={stress.base_currency} />
          ) : null}
        </>
      )}
    </Card>
  )
}
