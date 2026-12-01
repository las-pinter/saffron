import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { Card } from '@/components/Card'
import { ErrorText } from '@/components/Feedback'
import { accountName, formatMoney, type Account, type Portfolio } from '@/lib/book'
import { formatDate, formatPercent, formatPoints, formatShare } from '@/lib/format'
import {
  percentagePointGap,
  type Performance,
  type Positions,
  type Range,
  type Share,
} from '@/lib/performance'
import { NoPortfolioCard } from '@/portfolio/NoPortfolioCard'
import { AttentionList } from '@/alerts/AttentionList'
import { usePortfolio } from '@/portfolio/context'
import { LineChart } from './LineChart'
import { RangePicker } from '@/components/RangePicker'
import { useOverview } from './useOverview'

/** Whether a decimal text is above, below, or at zero. */
function direction(value: string | null): 'up' | 'down' | 'flat' {
  if (value === null) return 'flat'
  const number = Number(value)
  if (!Number.isFinite(number) || number === 0) return 'flat'
  return number > 0 ? 'up' : 'down'
}

function NetWorth({ performance, positions }: { performance: Performance; positions: Positions }) {
  const { t } = useTranslation()
  const way = direction(performance.day_change_value)
  const trend =
    way === 'up' ? 'text-sf-gain' : way === 'down' ? 'text-sf-loss' : 'text-sf-text-muted'
  const gap = percentagePointGap(performance.twr_percent, performance.benchmark_percent)

  return (
    <Card title={t('overview.netWorth')}>
      <div className="flex flex-wrap items-start justify-between gap-6">
        <div>
          <p className="font-heading text-4xl font-semibold tracking-tight sm:text-5xl">
            {formatMoney(positions.total, positions.base_currency)}
          </p>
          {performance.day_change_value === null ? null : (
            <p className={`mt-2 text-sm font-semibold ${trend}`}>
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
          )}
        </div>
        <dl className="grid grid-cols-2 gap-x-8 gap-y-3 text-sm sm:grid-cols-3">
          <div>
            <dt className="text-xs text-sf-text-muted">{t('overview.twr')}</dt>
            <dd className="mt-0.5 text-lg font-semibold">
              {formatPercent(performance.twr_percent)}
            </dd>
          </div>
          <div>
            <dt className="text-xs text-sf-text-muted">{t('overview.xirr')}</dt>
            <dd className="mt-0.5 text-lg font-semibold">
              {formatPercent(performance.xirr_percent)}
            </dd>
          </div>
          <div>
            <dt className="text-xs text-sf-text-muted">{t('overview.versusBenchmark')}</dt>
            <dd
              className={`mt-0.5 text-lg font-semibold ${
                direction(gap) === 'up'
                  ? 'text-sf-gain'
                  : direction(gap) === 'down'
                    ? 'text-sf-loss'
                    : ''
              }`}
            >
              {gap === null
                ? '—'
                : `${direction(gap) === 'down' ? '▼ ' : direction(gap) === 'up' ? '▲ ' : ''}${formatPoints(gap)}`}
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
        <p className="mt-2 text-xs text-sf-text-muted">{t('overview.indexed')}</p>
      </div>
    </Card>
  )
}

function Holdings({ positions, accounts }: { positions: Positions; accounts: Account[] | null }) {
  const { t } = useTranslation()

  return (
    <Card title={t('overview.holdings.title')} description={t('overview.holdings.description')}>
      {positions.positions.length === 0 ? (
        <p className="text-sm text-sf-text-muted">
          {Number(positions.total) === 0
            ? t('overview.holdings.empty')
            : t('overview.holdings.emptySecurities')}
        </p>
      ) : (
        <div className="overflow-x-auto">
          <table className="w-full border-collapse text-sm">
            <thead>
              <tr className="text-left text-xs text-sf-text-muted">
                <th scope="col" className="py-2 pr-3 font-medium">
                  {t('overview.holdings.instrument')}
                </th>
                <th scope="col" className="py-2 pr-3 font-medium">
                  {t('overview.holdings.account')}
                </th>
                <th scope="col" className="py-2 pr-3 text-right font-medium">
                  {t('overview.holdings.value')}
                </th>
                <th scope="col" className="py-2 pr-3 text-right font-medium">
                  {t('overview.holdings.today')}
                </th>
                <th scope="col" className="py-2 text-right font-medium">
                  {t('overview.holdings.weight')}
                </th>
              </tr>
            </thead>
            <tbody>
              {positions.positions.map((row) => (
                <tr
                  key={`${row.account_id}:${row.instrument_id}`}
                  className="border-t border-sf-divider"
                >
                  <th scope="row" className="max-w-56 py-2 pr-3 text-left font-medium break-words">
                    <Link to={`/holdings/${row.instrument_id}`} className="no-underline">
                      {row.instrument_name}
                    </Link>
                  </th>
                  <td className="max-w-40 py-2 pr-3 break-words text-sf-text-secondary">
                    {accountName(accounts, row.account_id)}
                  </td>
                  <td className="py-2 pr-3 text-right font-semibold whitespace-nowrap">
                    {formatMoney(row.value, positions.base_currency)}
                    {row.latest_price?.stale ? (
                      <span className="ml-1 text-xs font-normal text-sf-text-muted">
                        {t('holdings.positions.stale')}
                      </span>
                    ) : null}
                  </td>
                  <td className="py-2 pr-3 text-right whitespace-nowrap">
                    {row.day_change_value === null ? (
                      '—'
                    ) : (
                      <span
                        className={
                          direction(row.day_change_value) === 'up'
                            ? 'text-sf-gain'
                            : direction(row.day_change_value) === 'down'
                              ? 'text-sf-loss'
                              : ''
                        }
                      >
                        {direction(row.day_change_value) === 'up'
                          ? '▲ '
                          : direction(row.day_change_value) === 'down'
                            ? '▼ '
                            : ''}
                        {formatMoney(row.day_change_value, positions.base_currency)}
                        {row.day_change_percent === null
                          ? null
                          : ` ${formatPercent(row.day_change_percent)}`}
                      </span>
                    )}
                  </td>
                  <td className="py-2 text-right whitespace-nowrap">
                    {formatShare(row.weight_percent)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      <Link to="/holdings" className="mt-4 inline-block text-sm font-medium">
        {t('overview.holdings.manage')}
      </Link>
    </Card>
  )
}

function ShareBar({ share }: { share: Share }) {
  const { t } = useTranslation()
  const weight = Math.min(100, Math.max(0, Number(share.weight_percent)))
  const target = share.target_percent === null ? null : Number(share.target_percent)
  const clampedTarget = target === null ? null : Math.min(100, Math.max(0, target))

  return (
    <li>
      <div className="flex flex-wrap justify-between gap-2 text-sm">
        <span>{t(`assetClass.${share.key}`)}</span>
        <span>
          <strong>{formatShare(share.weight_percent)}</strong>{' '}
          <span className="text-sf-text-muted">
            {target === null
              ? t('overview.allocation.noTarget')
              : t('overview.allocation.target', { target: formatShare(share.target_percent) })}
          </span>
        </span>
      </div>
      <div className="relative mt-1.5 h-2 rounded bg-sf-divider" aria-hidden="true">
        <div className="h-2 rounded bg-sf-accent" style={{ width: `${weight.toString()}%` }} />
        {clampedTarget === null ? null : (
          <div
            className="absolute -top-1 h-4 w-0.5 bg-sf-text"
            style={{ left: `${clampedTarget.toString()}%` }}
          />
        )}
      </div>
    </li>
  )
}

function Allocation({ performance }: { performance: Performance }) {
  const { t } = useTranslation()
  const shares = performance.allocation.asset_class
  const regions = performance.allocation.region
    .map((share) => `${t(`region.${share.key}`)} ${formatShare(share.weight_percent)}`)
    .join(', ')

  return (
    <Card title={t('overview.allocation.title')} description={t('overview.allocation.description')}>
      {shares.length === 0 ? (
        <p className="text-sm text-sf-text-muted">{t('overview.allocation.empty')}</p>
      ) : (
        <ul className="space-y-3">
          {shares.map((share) => (
            <ShareBar key={share.key} share={share} />
          ))}
        </ul>
      )}
      {regions === '' ? null : (
        <p className="mt-4 text-sm text-sf-text-secondary">{t('overview.regions', { regions })}</p>
      )}
    </Card>
  )
}

/** Every valuation the report had to make with zero, from the range and the last day. */
function Gaps({ performance, positions }: { performance: Performance; positions: Positions }) {
  const { t } = useTranslation()
  const instruments = new Set([
    ...performance.unpriced_instruments,
    ...positions.unpriced_instruments,
  ])
  const currencies = [
    ...new Set([...performance.unpriced_currencies, ...positions.unpriced_currencies]),
  ]

  return (
    <>
      {instruments.size === 0 ? null : (
        <p className="text-sm text-sf-text-muted">
          {t('overview.unpriced', { count: instruments.size })}
        </p>
      )}
      {currencies.length === 0 ? null : (
        <p className="text-sm text-sf-text-muted">
          {t('overview.unpricedCurrencies', { currencies: currencies.join(', ') })}
        </p>
      )}
    </>
  )
}

interface ViewProps {
  portfolio: Portfolio
}

/** One portfolio's page; keyed by portfolio id so a switch starts clean. */
function OverviewView({ portfolio }: ViewProps) {
  const { t } = useTranslation()
  const [range, setRange] = useState<Range>('YTD')
  const overview = useOverview(portfolio.id, range)

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-end justify-between gap-4">
        <header>
          <h1 className="font-heading text-3xl font-semibold tracking-tight">
            {t('overview.title')}
          </h1>
          <p className="mt-1 text-sm text-sf-text-muted">
            {t('overview.subtitle', {
              name: portfolio.name,
              date: formatDate(overview.positions?.as_of ?? portfolio.created_at.slice(0, 10)),
            })}
          </p>
        </header>
        <RangePicker value={range} onChange={setRange} />
      </div>
      {overview.error ? <ErrorText>{overview.error}</ErrorText> : null}
      {overview.error === null && (overview.performance === null || overview.positions === null) ? (
        <p role="status" className="text-sm text-sf-text-muted">
          {t('common.loading')}
        </p>
      ) : null}
      {overview.error === null && overview.performance !== null && overview.positions !== null ? (
        <>
          <NetWorth performance={overview.performance} positions={overview.positions} />
          <AttentionList portfolioId={portfolio.id} />
          <Holdings positions={overview.positions} accounts={overview.accounts} />
          <Allocation performance={overview.performance} />
          <Gaps performance={overview.performance} positions={overview.positions} />
        </>
      ) : null}
    </div>
  )
}

/** The portfolio at a glance: value, returns, the chart, holdings, and allocation. */
export function OverviewPage() {
  const { t } = useTranslation()
  const { selected, portfolios, loading, error: portfolioError } = usePortfolio()

  if (selected) return <OverviewView key={selected.id} portfolio={selected} />

  return (
    <div className="space-y-6">
      <header>
        <h1 className="font-heading text-3xl font-semibold tracking-tight">
          {t('overview.title')}
        </h1>
        <p className="mt-1 text-sm text-sf-text-muted">{t('overview.subtitleEmpty')}</p>
      </header>
      {loading ? (
        <p role="status" className="text-sm text-sf-text-muted">
          {t('common.loading')}
        </p>
      ) : null}
      {portfolioError ? <ErrorText>{portfolioError}</ErrorText> : null}
      {portfolios !== null && portfolios.every((portfolio) => portfolio.archived_at !== null) ? (
        <NoPortfolioCard />
      ) : null}
    </div>
  )
}
