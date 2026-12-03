import type { ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { formatMoney } from '@/lib/book'
import { formatDate } from '@/lib/format'
import type { TaxYear } from '@/lib/tax'

/** A table wider than its card, focusable so a keyboard can scroll it. */
function ScrollBox({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div
      role="region"
      aria-label={label}
      tabIndex={0}
      className="overflow-x-auto rounded focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sf-accent"
    >
      {children}
    </div>
  )
}

/** The design's direction mark, so colour is never the only signal. */
function Direction({ value }: { value: string }) {
  const amount = Number(value)
  if (amount === 0) return null
  return <span aria-hidden="true">{amount > 0 ? '▲ ' : '▼ '}</span>
}

/** The year's sales, each with the cost basis it took and the counted amount. */
export function SalesTable({ data }: { data: TaxYear }) {
  const { t } = useTranslation()
  return (
    <Card title={t('tax.sales')} description={t('tax.salesRule')}>
      {data.sales.length === 0 ? (
        <p className="text-sm text-sf-text-muted">{t('tax.empty')}</p>
      ) : (
        <ScrollBox label={t('tax.scrollable', { name: t('tax.sales') })}>
          <table className="w-full border-collapse text-sm">
            <thead>
              <tr className="text-left text-xs text-sf-text-muted">
                <th scope="col" className="py-2 pr-4 font-medium">
                  {t('tax.columns.date')}
                </th>
                <th scope="col" className="py-2 pr-4 font-medium">
                  {t('tax.columns.instrument')}
                </th>
                <th scope="col" className="py-2 pr-4 text-right font-medium">
                  {t('tax.columns.gross')}
                </th>
                <th scope="col" className="py-2 pr-4 text-right font-medium">
                  {t('tax.columns.fee')}
                </th>
                <th scope="col" className="py-2 pr-4 text-right font-medium">
                  {t('tax.columns.cost')}
                </th>
                <th scope="col" className="py-2 pr-4 text-right font-medium">
                  {t('tax.columns.deemed')}
                </th>
                <th scope="col" className="py-2 pr-4 text-right font-medium">
                  {t('tax.columns.gain')}
                </th>
                <th scope="col" className="py-2 pr-4 text-right font-medium">
                  {t('tax.columns.applied')}
                </th>
                <th scope="col" className="py-2 text-right font-medium">
                  {t('tax.columns.rule')}
                </th>
              </tr>
            </thead>
            <tbody>
              {data.sales.map((sale) => (
                <tr key={sale.transaction_id} className="border-t border-sf-divider">
                  <td className="py-2 pr-4 whitespace-nowrap">{formatDate(sale.date)}</td>
                  <td className="max-w-48 truncate py-2 pr-4">
                    {sale.instrument ?? `#${sale.instrument_id}`}
                  </td>
                  <td className="py-2 pr-4 text-right tabular-nums">
                    {formatMoney(sale.gross, data.currency)}
                  </td>
                  <td className="py-2 pr-4 text-right tabular-nums">
                    {formatMoney(sale.fee, data.currency)}
                  </td>
                  <td className="py-2 pr-4 text-right tabular-nums">
                    {formatMoney(sale.actual_cost, data.currency)}
                  </td>
                  <td className="py-2 pr-4 text-right tabular-nums">
                    {formatMoney(sale.deemed_cost, data.currency)}
                  </td>
                  <td
                    className={`py-2 pr-4 text-right tabular-nums ${
                      Number(sale.gain) > 0
                        ? 'text-sf-gain'
                        : Number(sale.gain) < 0
                          ? 'text-sf-loss'
                          : 'text-sf-text-muted'
                    }`}
                  >
                    <Direction value={sale.gain} />
                    {formatMoney(sale.gain, data.currency)}
                  </td>
                  <td
                    className={`py-2 pr-4 text-right tabular-nums text-sf-text-muted ${
                      Number(sale.applied) === Number(sale.gain) ? '' : 'line-through'
                    }`}
                  >
                    {formatMoney(sale.applied, data.currency)}
                  </td>
                  <td className="py-2 text-right text-xs text-sf-text-muted">
                    {t(`tax.rules.${sale.rule}`)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </ScrollBox>
      )}
      {data.sales.length === 0 ? null : (
        <p className="mt-3 text-xs text-sf-text-muted">{t('tax.appliedHint')}</p>
      )}
    </Card>
  )
}

/** The year's dividends and fund distributions. */
export function DividendsTable({ data }: { data: TaxYear }) {
  const { t } = useTranslation()
  return (
    <Card title={t('tax.dividends')} description={t('tax.dividendsRule')}>
      {data.dividends.length === 0 ? (
        <p className="text-sm text-sf-text-muted">{t('tax.empty')}</p>
      ) : (
        <ScrollBox label={t('tax.scrollable', { name: t('tax.dividends') })}>
          <table className="w-full border-collapse text-sm">
            <thead>
              <tr className="text-left text-xs text-sf-text-muted">
                <th scope="col" className="py-2 pr-4 font-medium">
                  {t('tax.columns.date')}
                </th>
                <th scope="col" className="py-2 pr-4 font-medium">
                  {t('tax.columns.source')}
                </th>
                <th scope="col" className="py-2 pr-4 text-right font-medium">
                  {t('tax.columns.gross')}
                </th>
                <th scope="col" className="py-2 pr-4 text-right font-medium">
                  {t('tax.columns.taxable')}
                </th>
                <th scope="col" className="py-2 text-right font-medium">
                  {t('tax.columns.withheld')}
                </th>
              </tr>
            </thead>
            <tbody>
              {data.dividends.map((dividend, index) => (
                <tr key={`${dividend.date}-${index}`} className="border-t border-sf-divider">
                  <td className="py-2 pr-4 whitespace-nowrap">{formatDate(dividend.date)}</td>
                  <td className="py-2 pr-4 text-xs text-sf-text-muted">
                    {t(`tax.sources.${dividend.source}`)}
                  </td>
                  <td className="py-2 pr-4 text-right tabular-nums">
                    {formatMoney(dividend.gross, data.currency)}
                  </td>
                  <td className="py-2 pr-4 text-right tabular-nums">
                    {formatMoney(dividend.taxable, data.currency)}
                  </td>
                  <td className="py-2 text-right tabular-nums">
                    {formatMoney(dividend.withheld, data.currency)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </ScrollBox>
      )}
    </Card>
  )
}

/** The equity savings account's withdrawals and closings; deposits are not taxed. */
export function OstTable({ data }: { data: TaxYear }) {
  const { t } = useTranslation()
  const events = data.ost.filter((event) => event.kind !== 'deposit')
  if (events.length === 0) return null
  return (
    <Card title={t('tax.ost')} description={t('tax.ostRule')}>
      <ScrollBox label={t('tax.scrollable', { name: t('tax.ost') })}>
        <table className="w-full border-collapse text-sm">
          <thead>
            <tr className="text-left text-xs text-sf-text-muted">
              <th scope="col" className="py-2 pr-4 font-medium">
                {t('tax.columns.date')}
              </th>
              <th scope="col" className="py-2 pr-4 font-medium">
                {t('tax.columns.kind')}
              </th>
              <th scope="col" className="py-2 pr-4 text-right font-medium">
                {t('tax.columns.amount')}
              </th>
              <th scope="col" className="py-2 pr-4 text-right font-medium">
                {t('tax.columns.value')}
              </th>
              <th scope="col" className="py-2 pr-4 text-right font-medium">
                {t('tax.columns.taxable')}
              </th>
              <th scope="col" className="py-2 text-right font-medium">
                {t('tax.columns.withheld')}
              </th>
            </tr>
          </thead>
          <tbody>
            {events.map((event, index) => (
              <tr
                key={`${event.account_id}-${event.date}-${event.kind}-${index}`}
                className="border-t border-sf-divider"
              >
                <td className="py-2 pr-4 whitespace-nowrap">{formatDate(event.date)}</td>
                <td className="py-2 pr-4 text-xs text-sf-text-muted">
                  {t(`tax.kinds.${event.kind}`)}
                </td>
                <td className="py-2 pr-4 text-right tabular-nums">
                  {formatMoney(event.amount, data.currency)}
                </td>
                <td className="py-2 pr-4 text-right tabular-nums">
                  {formatMoney(event.fair_value, data.currency)}
                </td>
                <td className="py-2 pr-4 text-right tabular-nums">
                  {Number(event.loss) > 0
                    ? formatMoney(`-${event.loss}`, data.currency)
                    : formatMoney(event.taxable, data.currency)}
                </td>
                <td className="py-2 text-right tabular-nums">
                  {formatMoney(event.withheld, data.currency)}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </ScrollBox>
    </Card>
  )
}
