import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { ErrorText } from '@/components/Feedback'
import { formatMoney, type Portfolio } from '@/lib/book'
import { useErrorMessage } from '@/lib/errors'
import { useLatestRead } from '@/lib/latestRead'
import { getTax, type TaxYear } from '@/lib/tax'
import { NoPortfolioCard } from '@/portfolio/NoPortfolioCard'
import { usePortfolio } from '@/portfolio/context'
import { DividendsTable, OstTable, SalesTable } from './tables'

/** The years whose rules the estimate applies. */
const FIRST_YEAR = 2026
const LAST_YEAR = 2100

function Figure({ label, value, currency }: { label: string; value: string; currency: string }) {
  return (
    <div>
      <dt className="text-xs text-sf-text-muted">{label}</dt>
      <dd className="mt-1 text-lg font-semibold tabular-nums">{formatMoney(value, currency)}</dd>
    </div>
  )
}

/** The due figure with the design's direction mark, so colour is never the only signal. */
function DueFigure({ data }: { data: TaxYear }) {
  const { t } = useTranslation()
  const due = Number(data.due)
  return (
    <div>
      <dt className="text-xs text-sf-text-muted">{t('tax.due')}</dt>
      <dd
        className={`mt-1 text-lg font-semibold tabular-nums ${
          due > 0 ? 'text-sf-loss' : due < 0 ? 'text-sf-gain' : ''
        }`}
      >
        {due === 0 ? null : <span aria-hidden="true">{due > 0 ? '▲ ' : '▼ '}</span>}
        {formatMoney(data.due, data.currency)}
      </dd>
    </div>
  )
}

function Summary({ data }: { data: TaxYear }) {
  const { t } = useTranslation()
  return (
    <Card title={t('tax.summary')} description={t('tax.summaryDescription')}>
      <dl className="grid grid-cols-2 gap-4 sm:grid-cols-4">
        <Figure label={t('tax.taxable')} value={data.taxable_income} currency={data.currency} />
        <Figure label={t('tax.tax')} value={data.tax} currency={data.currency} />
        <Figure label={t('tax.withheld')} value={data.withheld} currency={data.currency} />
        <DueFigure data={data} />
      </dl>
      <dl className="mt-5 grid grid-cols-2 gap-4 border-t border-sf-divider pt-4 text-sm sm:grid-cols-4">
        <Figure label={t('tax.gains')} value={data.gains} currency={data.currency} />
        <Figure label={t('tax.carryIn')} value={data.loss_carry_in} currency={data.currency} />
        <Figure label={t('tax.used')} value={data.offset} currency={data.currency} />
        <Figure label={t('tax.carryOut')} value={data.loss_carry_out} currency={data.currency} />
      </dl>
    </Card>
  )
}

/** One year of one portfolio, keyed by the year and the other-income input. */
function YearView({
  portfolio,
  year,
  other,
}: {
  portfolio: Portfolio
  year: number
  other: string | undefined
}) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const read = useLatestRead()
  const [data, setData] = useState<TaxYear | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [loading, setLoading] = useState(true)

  useEffect(() => {
    const token = read.start()
    getTax(portfolio.id, year, other)
      .then((view) => {
        if (read.isLatest(token)) setData(view)
      })
      .catch((failure: unknown) => {
        if (read.isLatest(token)) setError(messageOf(failure))
      })
      .finally(() => {
        if (read.isLatest(token)) setLoading(false)
      })
  }, [portfolio.id, year, other, read, messageOf])

  return (
    <>
      {loading ? (
        <p role="status" className="text-sm text-sf-text-muted">
          {t('common.loading')}
        </p>
      ) : null}
      {error ? <ErrorText>{error}</ErrorText> : null}
      {data ? (
        <>
          <Summary data={data} />
          <SalesTable data={data} />
          <DividendsTable data={data} />
          <OstTable data={data} />
          {data.notices.length === 0 ? null : (
            <Card title={t('tax.notices')}>
              <ul className="list-disc space-y-2 pl-5 text-sm text-sf-text-muted">
                {data.notices.map((notice) => (
                  <li key={notice}>{notice}</li>
                ))}
              </ul>
            </Card>
          )}
        </>
      ) : null}
    </>
  )
}

/** One portfolio's tax estimate, with the year the owner asks for. */
function TaxView({ portfolio }: { portfolio: Portfolio }) {
  const { t } = useTranslation()
  const [year, setYear] = useState(() => Math.max(FIRST_YEAR, new Date().getFullYear()))
  const [other, setOther] = useState('')

  return (
    <>
      <Card title={t('tax.year', { year })}>
        <div className="flex flex-wrap items-start gap-3">
          <div className="flex items-center gap-3">
            <button
              type="button"
              className="rounded-md border border-sf-border px-3 py-1.5 text-sm font-medium disabled:opacity-40"
              onClick={() => setYear((current) => current - 1)}
              disabled={year <= FIRST_YEAR}
            >
              {t('tax.yearPrev')}
            </button>
            <button
              type="button"
              className="rounded-md border border-sf-border px-3 py-1.5 text-sm font-medium disabled:opacity-40"
              onClick={() => setYear((current) => current + 1)}
              disabled={year >= LAST_YEAR}
            >
              {t('tax.yearNext')}
            </button>
          </div>
          <div className="flex flex-col gap-1 text-xs text-sf-text-muted sm:ml-auto">
            <label htmlFor="tax-other-income">{t('tax.otherIncome')}</label>
            <input
              id="tax-other-income"
              type="text"
              inputMode="decimal"
              value={other}
              placeholder="0"
              aria-describedby="tax-other-income-hint"
              onChange={(event) => setOther(event.target.value)}
              className="w-40 rounded-md border border-sf-border bg-transparent px-3 py-1.5 text-sm text-foreground"
            />
            <span id="tax-other-income-hint" className="max-w-60">
              {t('tax.otherIncomeHint')}
            </span>
          </div>
        </div>
      </Card>
      <YearView
        key={`${year}-${other}`}
        portfolio={portfolio}
        year={year}
        other={other.trim() === '' ? undefined : other.trim()}
      />
    </>
  )
}

/** The Finnish tax estimate of one portfolio and year. */
export function TaxPage() {
  const { t } = useTranslation()
  const { portfolios, selected, loading, error } = usePortfolio()

  return (
    <div className="space-y-6">
      <header>
        <h1 className="font-heading text-3xl font-semibold tracking-tight">{t('tax.title')}</h1>
        <p className="mt-1 text-sm text-sf-text-muted">
          {selected
            ? t('tax.subtitle', { name: selected.name, currency: 'EUR' })
            : t('tax.subtitleEmpty')}
        </p>
      </header>
      {loading ? (
        <p role="status" className="text-sm text-sf-text-muted">
          {t('common.loading')}
        </p>
      ) : null}
      {error ? <ErrorText>{error}</ErrorText> : null}
      {portfolios !== null && portfolios.every((portfolio) => portfolio.archived_at !== null) ? (
        <NoPortfolioCard />
      ) : null}
      {selected ? <TaxView key={selected.id} portfolio={selected} /> : null}
    </div>
  )
}
