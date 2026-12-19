import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link, useParams } from 'react-router'
import { Card } from '@/components/Card'
import { ErrorText } from '@/components/Feedback'
import { RangePicker } from '@/components/RangePicker'
import { accountName, formatMoney, formatQuantity, type Portfolio } from '@/lib/book'
import { formatDate, formatShare } from '@/lib/format'
import type { Range } from '@/lib/performance'
import { NoPortfolioCard } from '@/portfolio/NoPortfolioCard'
import { RuleList } from '@/alerts/RuleList'
import { INSTRUMENT_KINDS } from '@/lib/alerts'
import { usePortfolio } from '@/portfolio/context'
import { FormulasSection } from '@/pages/formulas/FormulasSection'
import { AiSection } from './holding/AiSection'
import { DataOddsSection } from './holding/DataOddsSection'
import { FundIsinForm } from './holding/FundIsinForm'
import { HoldingTransactions } from './holding/HoldingTransactions'
import { ManualPriceForm } from './holding/ManualPriceForm'
import { NewsSection } from './holding/NewsSection'
import { OutlookSection } from './holding/OutlookSection'
import { PriceChart } from './holding/PriceChart'
import { ReasonSection } from './holding/ReasonSection'
import { SellCostSection } from './holding/SellCostSection'
import { useHolding } from './holding/useHolding'

/** A gain or loss colour; a missing figure stays muted. */
function unrealisedTone(value: string | null): string {
  if (value === null) return 'text-sf-text-muted'
  const number = Number(value)
  return number < 0 ? 'text-sf-loss' : number > 0 ? 'text-sf-gain' : ''
}

interface BodyProps {
  portfolio: Portfolio
  instrumentId: number
  range: Range
}

/** One portfolio's view of one instrument; keyed by portfolio so a switch starts clean. */
function HoldingBody({ portfolio, instrumentId, range }: BodyProps) {
  const { t } = useTranslation()
  const holding = useHolding(portfolio.id, instrumentId, range)
  // A save on this page changes the figures above, the sell-cost prefill, and
  // the formula values, so one counter tells those panels to start again.
  const [version, setVersion] = useState(0)

  async function reload() {
    await holding.reload()
    setVersion((current) => current + 1)
  }

  const instrument = holding.instrument
  const price = instrument?.latest_price ?? null
  const accounts = holding.accounts
  const rows = holding.positions
  const lots = (holding.holdings ?? []).filter((state) =>
    state.holdings.some((row) => row.instrument_id === instrumentId),
  )
  const canWrite = portfolio.role !== 'viewer'
  // The server converts the basis to the price's currency, so the line always fits.
  const costRow = rows.find((row) => row.average_cost_instrument !== null)
  const averageCost =
    costRow?.average_cost_instrument === undefined || costRow?.average_cost_instrument === null
      ? null
      : Number(costRow.average_cost_instrument)
  const first = holding.prices?.[0]?.date ?? ''
  const last = holding.prices?.[holding.prices.length - 1]?.date ?? ''
  const buys = [...(holding.transactions ?? [])]
    .filter((row) => row.instrument_id === instrumentId && row.kind === 'buy')
    .map((row) => row.date)
    .filter((date) => date >= first && date <= last)
    .sort()
  const buyDays = [...new Set(buys)]
  const history = (holding.prices ?? []).map((point) => ({
    date: point.date,
    value: Number(point.close),
  }))
  const ownRows = [...(holding.transactions ?? [])]
    .filter((row) => row.instrument_id === instrumentId)
    .reverse()
  // The gap to report is this instrument's own currency, not any account's.
  const instrumentUnrated =
    instrument !== null && holding.unpricedCurrencies.includes(instrument.currency)
  const unvaluedAccounts = lots.filter(
    (state) => !rows.some((row) => row.account_id === state.account_id),
  )
  const listing = instrument?.listings.find((entry) => entry.is_primary) ?? instrument?.listings[0]
  // A price entered by hand is a price the provider cannot supply; the form
  // shows while no price is known and while the latest one is the owner's.
  // Instrument prices are global, so any signed-in user may enter one, as with
  // the manual price route itself; the portfolio role does not gate it.
  const canEnterPrice = price === null || price.source === 'manual'

  return (
    <>
      {holding.error ? <ErrorText>{holding.error}</ErrorText> : null}
      {instrument === null && holding.error === null ? (
        <p role="status" className="text-sm text-sf-text-muted">
          {t('common.loading')}
        </p>
      ) : null}
      {instrument ? (
        <>
          <div className="flex flex-wrap items-end justify-between gap-4">
            <div>
              <h1 className="font-heading text-3xl font-semibold tracking-tight">
                <span className="break-words">{instrument.name}</span>
              </h1>
              <p className="mt-1 text-sm text-sf-text-muted">
                {[listing?.symbol, instrument.isin, listing?.exchange, instrument.currency]
                  .filter((part) => part !== null && part !== undefined && part !== '')
                  .join(' · ')}
              </p>
            </div>
            <div className="text-right">
              <p className="font-heading text-3xl font-semibold">
                {price ? formatMoney(price.close, price.currency) : t('holding.noPrice')}
              </p>
              {price ? (
                <p className="mt-1 text-sm text-sf-text-muted">
                  {t('holdings.positions.priceDate', { date: formatDate(price.date) })}
                  {price.stale ? ` · ${t('holdings.positions.stale')}` : ''}
                </p>
              ) : null}
            </div>
          </div>
          <Card title={t('holding.priceTitle')}>
            {history.length === 0 ? (
              <p className="text-sm text-sf-text-muted">{t('holding.noHistory')}</p>
            ) : (
              <PriceChart
                points={history}
                averageCost={averageCost}
                buys={buyDays}
                currency={price?.currency ?? instrument.currency}
                label={t('holding.priceLabel', {
                  name: instrument.name,
                  from: formatDate(first),
                  to: formatDate(last),
                  count: buyDays.length,
                })}
              />
            )}
            <ul className="mt-2 flex flex-wrap items-center gap-4 text-xs text-sf-text-muted">
              <li className="flex items-center gap-1.5">
                <span aria-hidden="true" className="h-0.5 w-6 bg-sf-text" />
                {t('holding.legendPrice')}
              </li>
              {averageCost === null ? null : (
                <li className="flex items-center gap-1.5">
                  <span
                    aria-hidden="true"
                    className="w-6 border-t-2 border-dashed border-sf-accent"
                  />
                  {t('holding.legendAverageCost')}
                </li>
              )}
              {buyDays.length === 0 ? null : (
                <li className="flex items-center gap-1.5">
                  <span aria-hidden="true" className="h-2 w-2 rounded-full bg-sf-gain" />
                  {t('holding.legendBuys')}
                </li>
              )}
            </ul>
            {averageCost === null ? null : (
              <p className="mt-2 text-xs text-sf-text-muted">
                {t('holding.averageCostLine', {
                  cost: formatMoney(
                    costRow?.average_cost_instrument ?? null,
                    price?.currency ?? instrument.currency,
                  ),
                })}
              </p>
            )}
            {canEnterPrice ? (
              <ManualPriceForm
                key={instrument.id}
                instrumentId={instrument.id}
                currency={instrument.currency}
                onSaved={reload}
              />
            ) : null}
            {instrument.kind === 'fund' && instrument.isin === null ? (
              <FundIsinForm
                key={`isin:${instrument.id}`}
                instrumentId={instrument.id}
                onSaved={reload}
              />
            ) : null}
          </Card>
          <Card title={t('holding.lotsTitle')} description={t('holding.lotsDescription')}>
            {lots.length === 0 ? (
              <p className="text-sm text-sf-text-muted">{t('holding.noLots')}</p>
            ) : (
              lots.map((state) => {
                const row = state.holdings.find((entry) => entry.instrument_id === instrumentId)
                return (
                  <section key={state.account_id} className="mt-4 first:mt-0">
                    <div className="flex flex-wrap items-baseline justify-between gap-x-4">
                      <h3 className="font-heading text-base font-semibold">
                        {accountName(accounts, state.account_id)}
                      </h3>
                      <p className="text-sm text-sf-text-muted">
                        {t('holding.averageCost', {
                          cost: formatMoney(row?.average_cost ?? null, state.currency),
                          quantity: formatQuantity(row?.quantity ?? '0'),
                          count: Number(row?.quantity ?? '0'),
                        })}
                      </p>
                    </div>
                    <div className="mt-2 overflow-x-auto">
                      <table className="w-full border-collapse text-sm">
                        <thead>
                          <tr className="text-left text-xs text-sf-text-muted">
                            <th scope="col" className="py-2 pr-3 font-medium">
                              {t('holding.bought')}
                            </th>
                            <th scope="col" className="py-2 pr-3 text-right font-medium">
                              {t('holding.units')}
                            </th>
                            <th scope="col" className="py-2 text-right font-medium">
                              {t('holding.unitCost')}
                            </th>
                          </tr>
                        </thead>
                        <tbody>
                          {(row?.lots ?? []).map((lot, index) => (
                            <tr
                              key={`${lot.acquired}:${index.toString()}`}
                              className="border-t border-sf-divider"
                            >
                              <td className="py-2 pr-3 whitespace-nowrap">
                                {formatDate(lot.acquired)}
                              </td>
                              <td className="py-2 pr-3 text-right whitespace-nowrap">
                                {formatQuantity(lot.quantity)}
                              </td>
                              <td className="py-2 text-right whitespace-nowrap">
                                {formatMoney(lot.unit_cost, state.currency)}
                              </td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </div>
                  </section>
                )
              })
            )}
          </Card>
          <SellCostSection
            key={`sell-cost:${instrumentId.toString()}:${version.toString()}`}
            portfolioId={portfolio.id}
            instrumentId={instrumentId}
            accounts={accounts}
            lots={lots}
            latest={price === null ? null : { close: price.close, currency: price.currency }}
          />
          <ReasonSection
            key={`reason:${instrumentId.toString()}`}
            portfolioId={portfolio.id}
            instrumentId={instrumentId}
            canWrite={canWrite}
          />
          <DataOddsSection
            key={`odds:${instrumentId.toString()}`}
            portfolioId={portfolio.id}
            instrumentId={instrumentId}
            standIn={instrument.stand_in}
            canWrite={canWrite}
          />
          <OutlookSection
            key={`outlook:${instrumentId.toString()}`}
            portfolioId={portfolio.id}
            instrumentId={instrumentId}
            canWrite={canWrite}
          />
          <AiSection
            key={`ai:${instrumentId.toString()}`}
            portfolioId={portfolio.id}
            instrumentId={instrumentId}
            canWrite={canWrite}
          />
          <NewsSection
            key={`news:${instrumentId.toString()}`}
            portfolioId={portfolio.id}
            instrumentId={instrumentId}
          />
          <Card title={t('holding.statsTitle')} description={t('holding.statsDescription')}>
            {rows.length === 0 ? (
              <p className="text-sm text-sf-text-muted">
                {lots.length === 0
                  ? t('holding.notHeld')
                  : instrumentUnrated
                    ? t('holding.notRated')
                    : t('holding.notPriced')}
              </p>
            ) : null}
            {rows.length > 0 && unvaluedAccounts.length > 0 ? (
              <p className="mb-3 text-sm text-sf-text-muted">
                {t('holding.partial', { count: unvaluedAccounts.length })}
              </p>
            ) : null}
            {rows.length === 0
              ? null
              : rows.map((row) => (
                  <section key={row.account_id} className="mt-4 first:mt-0">
                    <h3 className="font-heading text-base font-semibold">
                      {accountName(accounts, row.account_id)}
                    </h3>
                    <dl className="mt-2 grid grid-cols-2 gap-x-6 gap-y-3 text-sm">
                      <div>
                        <dt className="text-xs text-sf-text-muted">{t('holding.shares')}</dt>
                        <dd className="mt-0.5 font-semibold">{formatQuantity(row.quantity)}</dd>
                      </div>
                      <div>
                        <dt className="text-xs text-sf-text-muted">{t('holding.value')}</dt>
                        <dd className="mt-0.5 font-semibold">
                          {formatMoney(row.value, holding.baseCurrency ?? '')}
                        </dd>
                      </div>
                      <div>
                        <dt className="text-xs text-sf-text-muted">{t('holding.weight')}</dt>
                        <dd className="mt-0.5 font-semibold">{formatShare(row.weight_percent)}</dd>
                      </div>
                      <div>
                        <dt className="text-xs text-sf-text-muted">{t('holding.unrealised')}</dt>
                        <dd className={`mt-0.5 font-semibold ${unrealisedTone(row.unrealised)}`}>
                          {row.unrealised === null
                            ? '—'
                            : `${Number(row.unrealised) < 0 ? '▼ ' : Number(row.unrealised) > 0 ? '▲ ' : ''}${formatMoney(row.unrealised, row.account_currency)}`}
                        </dd>
                      </div>
                    </dl>
                  </section>
                ))}
          </Card>
          <FormulasSection
            key={`formulas:${instrumentId.toString()}:${version.toString()}`}
            portfolio={portfolio}
            scope="holding"
            instrumentId={instrumentId}
            accounts={accounts}
          />
          {instrument ? (
            <Card
              title={t('alerts.rules.instrumentTitle')}
              description={t('alerts.rules.instrumentHint')}
            >
              <RuleList
                portfolio={portfolio}
                instrument={{ id: instrument.id, currency: instrument.currency }}
                kinds={INSTRUMENT_KINDS}
              />
            </Card>
          ) : null}
          <HoldingTransactions
            portfolioId={portfolio.id}
            instrument={instrument}
            accounts={accounts}
            lots={lots}
            rows={ownRows}
            canWrite={canWrite}
            reload={reload}
          />
        </>
      ) : null}
    </>
  )
}

/** One portfolio's view of one instrument; keyed by portfolio so a switch starts clean. */
function HoldingView({ portfolio, instrumentId }: { portfolio: Portfolio; instrumentId: number }) {
  const [range, setRange] = useState<Range>('1Y')

  return (
    <>
      <RangePicker value={range} onChange={setRange} />
      {/* Keyed by instrument: moving to another holding starts with its own data,
          never with the previous instrument's figures or lots. */}
      <HoldingBody
        key={`${portfolio.id.toString()}:${instrumentId.toString()}`}
        portfolio={portfolio}
        instrumentId={instrumentId}
        range={range}
      />
    </>
  )
}

/** One instrument's page: its price, purchase lots, figures, and transactions. */
export function HoldingPage() {
  const { t } = useTranslation()
  const params = useParams()
  const id = Number(params.instrumentId)
  const instrumentId = Number.isInteger(id) && id > 0 ? id : null
  const { portfolios, selected, loading, error } = usePortfolio()

  return (
    <div className="space-y-6">
      <nav aria-label={t('holding.breadcrumbLabel')} className="text-sm text-sf-text-muted">
        <Link to="/holdings" className="underline">
          {t('nav.holdings')}
        </Link>{' '}
        / {t('holding.title')}
      </nav>
      {instrumentId === null ? (
        <p className="text-sm text-sf-text-muted">{t('holding.unknown')}</p>
      ) : null}
      {instrumentId !== null && error ? <ErrorText>{error}</ErrorText> : null}
      {instrumentId !== null && selected === null && loading ? (
        <p role="status" className="text-sm text-sf-text-muted">
          {t('common.loading')}
        </p>
      ) : null}
      {instrumentId !== null && portfolios !== null && selected === null ? (
        <NoPortfolioCard />
      ) : null}
      {instrumentId !== null && selected ? (
        <HoldingView key={selected.id} portfolio={selected} instrumentId={instrumentId} />
      ) : null}
    </div>
  )
}
