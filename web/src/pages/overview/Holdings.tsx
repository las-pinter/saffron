import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { Card } from '@/components/Card'
import { FigureInfo } from '@/components/FigureInfo'
import { accountName, formatMoney, type Account } from '@/lib/book'
import { directionOf, formatPercent, formatShare } from '@/lib/format'
import type { Positions } from '@/lib/performance'

/** The portfolio's positions with their value, change, and weight. */
export function Holdings({
  positions,
  accounts,
}: {
  positions: Positions
  accounts: Account[] | null
}) {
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
                  <span className="inline-flex items-center gap-1.5">
                    {t('overview.holdings.value')}
                    <FigureInfo label={t('overview.holdings.value')}>
                      {t('overview.info.value')}
                    </FigureInfo>
                  </span>
                </th>
                <th scope="col" className="py-2 pr-3 text-right font-medium">
                  <span className="inline-flex items-center gap-1.5">
                    {t('overview.holdings.today')}
                    <FigureInfo label={t('overview.holdings.today')}>
                      {t('overview.info.todayRow')}
                    </FigureInfo>
                  </span>
                </th>
                <th scope="col" className="py-2 text-right font-medium">
                  <span className="inline-flex items-center gap-1.5">
                    {t('overview.holdings.weight')}
                    <FigureInfo label={t('overview.holdings.weight')}>
                      {t('overview.info.weight')}
                    </FigureInfo>
                  </span>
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
                          directionOf(row.day_change_value) === 'up'
                            ? 'text-sf-gain'
                            : directionOf(row.day_change_value) === 'down'
                              ? 'text-sf-loss'
                              : ''
                        }
                      >
                        {directionOf(row.day_change_value) === 'up'
                          ? '▲ '
                          : directionOf(row.day_change_value) === 'down'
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
