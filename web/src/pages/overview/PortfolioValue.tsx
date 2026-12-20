import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { FigureInfo } from '@/components/FigureInfo'
import { formatMoney } from '@/lib/book'
import { directionOf, formatDate, formatPercent, formatPoints } from '@/lib/format'
import { percentagePointGap, type Performance, type Positions } from '@/lib/performance'
import { LineChart } from './LineChart'

/** The portfolio's value, its returns, and the indexed chart against the benchmark. */
export function PortfolioValue({
  performance,
  positions,
}: {
  performance: Performance
  positions: Positions
}) {
  const { t } = useTranslation()
  const way = directionOf(performance.day_change_value)
  const trend =
    way === 'up' ? 'text-sf-gain' : way === 'down' ? 'text-sf-loss' : 'text-sf-text-muted'
  const gap = percentagePointGap(performance.twr_percent, performance.benchmark_percent)
  const cash = positions.cash_value == null ? null : Number(positions.cash_value)
  const cashKnown = cash !== null && Number.isFinite(cash) && cash !== 0
  const holdings = cashKnown ? Number(positions.total) - cash : null

  return (
    <Card title={t('overview.portfolioValue')}>
      <div className="flex flex-wrap items-start justify-between gap-6">
        <div>
          <div className="flex flex-wrap items-center gap-2">
            <p className="font-heading text-4xl font-semibold tracking-tight sm:text-5xl">
              {formatMoney(positions.total, positions.base_currency)}
            </p>
            <FigureInfo label={t('overview.portfolioValue')}>
              {t('overview.info.portfolioValue')}
            </FigureInfo>
          </div>
          {cashKnown && holdings !== null ? (
            <p className="mt-1 text-sm text-sf-text-muted">
              {t('overview.valueBreakdown', {
                holdings: formatMoney(String(holdings), positions.base_currency),
                cash: formatMoney(positions.cash_value, positions.base_currency),
              })}
            </p>
          ) : null}
          {cashKnown && cash < 0 ? (
            <p className="mt-1 text-sm text-sf-loss">{t('overview.cashOverdrawn')}</p>
          ) : null}
          {performance.day_change_value === null ? null : (
            <div className="mt-2 flex items-center gap-2">
              <p className={`text-sm font-semibold ${trend}`}>
                {way === 'up' ? '▲ ' : way === 'down' ? '▼ ' : ''}
                {performance.day_change_percent === null
                  ? t('overview.todayValue', {
                      change: formatMoney(performance.day_change_value, positions.base_currency),
                    })
                  : t('overview.today', {
                      change: formatMoney(performance.day_change_value, positions.base_currency),
                      percent: formatPercent(performance.day_change_percent),
                    })}
              </p>
              <FigureInfo label={t('overview.todayName')}>{t('overview.info.today')}</FigureInfo>
            </div>
          )}
        </div>
        <dl className="grid grid-cols-2 gap-x-8 gap-y-3 text-sm sm:grid-cols-3">
          <div>
            <dt className="flex items-center gap-1.5 text-xs text-sf-text-muted">
              {t('overview.twr')}
              <FigureInfo label={t('overview.twr')}>{t('overview.info.twr')}</FigureInfo>
            </dt>
            <dd className="mt-0.5 text-lg font-semibold">
              {formatPercent(performance.twr_percent)}
            </dd>
          </div>
          <div>
            <dt className="flex items-center gap-1.5 text-xs text-sf-text-muted">
              {t('overview.xirr')}
              <FigureInfo label={t('overview.xirr')}>{t('overview.info.xirr')}</FigureInfo>
            </dt>
            <dd className="mt-0.5 text-lg font-semibold">
              {formatPercent(performance.xirr_percent)}
            </dd>
          </div>
          <div>
            <dt className="flex items-center gap-1.5 text-xs text-sf-text-muted">
              {t('overview.versusBenchmark')}
              <FigureInfo label={t('overview.versusBenchmark')}>
                {t('overview.info.benchmark')}
              </FigureInfo>
            </dt>
            <dd
              className={`mt-0.5 text-lg font-semibold ${
                directionOf(gap) === 'up'
                  ? 'text-sf-gain'
                  : directionOf(gap) === 'down'
                    ? 'text-sf-loss'
                    : ''
              }`}
            >
              {gap === null
                ? '—'
                : `${directionOf(gap) === 'down' ? '▼ ' : directionOf(gap) === 'up' ? '▲ ' : ''}${formatPoints(gap)}`}
            </dd>
          </div>
        </dl>
      </div>
      <div className="mt-6">
        <LineChart
          label={t('overview.chartLabel', {
            from: formatDate(performance.from),
            to: formatDate(performance.to),
            twr: formatPercent(performance.twr_percent),
            benchmark: formatPercent(performance.benchmark_percent),
          })}
          series={[
            {
              label: t('overview.portfolio'),
              points: performance.points.map((point) => ({
                date: point.date,
                value: Number(point.value),
              })),
              area: true,
              currency: positions.base_currency,
            },
            ...(performance.benchmark === null
              ? []
              : [
                  {
                    label: t('overview.benchmark'),
                    points: performance.benchmark.points.map((point) => ({
                      date: point.date,
                      value: Number(point.value),
                    })),
                    dashed: true,
                  },
                ]),
          ]}
        />
        <ul className="mt-2 flex flex-wrap items-center gap-4 text-xs text-sf-text-muted">
          <li className="flex items-center gap-1.5">
            <span aria-hidden="true" className="h-0.5 w-6 bg-sf-accent-strong" />
            {t('overview.portfolio')}
          </li>
          {performance.benchmark === null ? null : (
            <li className="flex items-center gap-1.5">
              <span
                aria-hidden="true"
                className="w-6 border-t-2 border-dashed border-sf-text-muted"
              />
              {t('overview.benchmark')}
            </li>
          )}
        </ul>
        <div className="mt-2 flex items-start gap-2">
          <p className="text-xs text-sf-text-muted">{t('overview.indexed')}</p>
          <FigureInfo label={t('overview.chart')}>{t('overview.info.chart')}</FigureInfo>
        </div>
      </div>
    </Card>
  )
}
