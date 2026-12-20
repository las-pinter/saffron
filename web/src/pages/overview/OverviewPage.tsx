import { useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useAuth } from '@/auth/context'
import { Card } from '@/components/Card'
import { FigureInfo } from '@/components/FigureInfo'
import { ErrorText, NoticeText } from '@/components/Feedback'
import { Button } from '@/components/ui/button'
import type { Portfolio } from '@/lib/book'
import { useErrorMessage } from '@/lib/errors'
import { formatDate, formatShare } from '@/lib/format'
import type { Performance, Positions, Range, Share } from '@/lib/performance'
import { refreshPrices } from '@/lib/refresh'
import { NoPortfolioCard } from '@/portfolio/NoPortfolioCard'
import { AttentionList } from '@/alerts/AttentionList'
import { usePortfolio } from '@/portfolio/context'
import { FormulasSection } from '@/pages/formulas/FormulasSection'
import { ExposureSection } from './ExposureSection'
import { ReviewSection } from './ReviewSection'
import { RiskSection } from './RiskSection'
import { ScanSection } from './ScanSection'
import { StressSection } from './StressSection'
import { Holdings } from './Holdings'
import { PortfolioValue } from './PortfolioValue'
import { RangePicker } from '@/components/RangePicker'
import { useOverview } from './useOverview'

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
    <Card
      title={t('overview.allocation.title')}
      description={t('overview.allocation.description')}
      info={
        <FigureInfo label={t('overview.allocation.title')}>
          {t('overview.info.allocation')}
        </FigureInfo>
      }
    >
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
        <div className="mt-4 flex items-start gap-2">
          <p className="text-sm text-sf-text-secondary">{t('overview.regions', { regions })}</p>
          <FigureInfo label={t('overview.regionsName')}>{t('overview.info.regions')}</FigureInfo>
        </div>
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

  if (instruments.size === 0 && currencies.length === 0) return null

  return (
    <div className="flex items-start gap-2">
      <div className="space-y-1">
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
      </div>
      <FigureInfo label={t('overview.unpricedName')}>{t('overview.info.unpriced')}</FigureInfo>
    </div>
  )
}

interface ViewProps {
  portfolio: Portfolio
}

/** One portfolio's page; keyed by portfolio id so a switch starts clean. */
function OverviewView({ portfolio }: ViewProps) {
  const { t } = useTranslation()
  const { user } = useAuth()
  const messageOf = useErrorMessage()
  const [range, setRangeState] = useState<Range>('YTD')
  const [refreshing, setRefreshing] = useState(false)
  const [refreshError, setRefreshError] = useState<string | null>(null)
  const [refreshNotice, setRefreshNotice] = useState<string | null>(null)
  // A refresh outlives a range change, so remember the range chosen last and
  // re-read that one when the refresh finishes.
  const rangeRef = useRef(range)
  function setRange(next: Range) {
    rangeRef.current = next
    setRangeState(next)
  }
  const overview = useOverview(portfolio.id, range)

  async function refresh() {
    setRefreshing(true)
    setRefreshError(null)
    setRefreshNotice(null)
    try {
      const done = await refreshPrices()
      const reloaded = await overview.reload(rangeRef.current)
      if (reloaded) {
        setRefreshNotice(
          done.failed === 0
            ? t('overview.refreshed', { quotes: done.quotes, rates: done.fx })
            : t('overview.refreshedPartial', {
                failed: done.failed,
                names: done.failed_names.join(', '),
              }),
        )
      }
    } catch (failure) {
      setRefreshError(messageOf(failure))
    } finally {
      setRefreshing(false)
    }
  }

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
        <div className="flex flex-wrap items-center gap-2">
          {user?.is_admin ? (
            <Button
              type="button"
              variant="outline"
              disabled={refreshing}
              onClick={() => void refresh()}
            >
              {refreshing ? t('overview.refreshing') : t('overview.refreshPrices')}
            </Button>
          ) : null}
          <RangePicker value={range} onChange={setRange} />
        </div>
      </div>
      {refreshError === null ? null : <ErrorText>{refreshError}</ErrorText>}
      {refreshNotice === null ? null : <NoticeText>{refreshNotice}</NoticeText>}
      {overview.error ? <ErrorText>{overview.error}</ErrorText> : null}
      {overview.error === null && (overview.performance === null || overview.positions === null) ? (
        <p role="status" className="text-sm text-sf-text-muted">
          {t('common.loading')}
        </p>
      ) : null}
      {overview.error === null && overview.performance !== null && overview.positions !== null ? (
        <>
          <PortfolioValue performance={overview.performance} positions={overview.positions} />
          <AttentionList portfolioId={portfolio.id} />
          <Holdings positions={overview.positions} accounts={overview.accounts} />
          <FormulasSection portfolio={portfolio} scope="portfolio" />
          <Allocation performance={overview.performance} />
          <ExposureSection
            key={`${portfolio.id.toString()}-${overview.version.toString()}`}
            portfolioId={portfolio.id}
          />
          <RiskSection
            key={`${portfolio.id.toString()}-${overview.version.toString()}`}
            portfolioId={portfolio.id}
          />
          <ReviewSection
            key={`${portfolio.id.toString()}-${overview.version.toString()}`}
            portfolioId={portfolio.id}
          />
          <StressSection
            key={`${portfolio.id.toString()}-${overview.version.toString()}`}
            portfolioId={portfolio.id}
          />
          <ScanSection portfolio={portfolio} canWrite={portfolio.role !== 'viewer'} />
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
