import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { Card } from '@/components/Card'
import { Button } from '@/components/ui/button'
import {
  accountName,
  countsCash,
  formatMoney,
  formatQuantity,
  holdingValue,
  isAccountClosed,
  type Account,
  type AccountHoldings,
  type Instrument,
} from '@/lib/book'
import { formatDate } from '@/lib/format'
import type { TransactionPreset } from './TransactionForm'

interface PositionsSectionProps {
  accounts: Account[] | null
  holdings: AccountHoldings[] | null
  instruments: Map<number, Instrument>
  canWrite: boolean
  /** Opens the transaction form with this instrument and account filled in. */
  onAdd: (preset: TransactionPreset) => void
}

/** What each account holds, with the value at the latest known price. */
export function PositionsSection({
  accounts,
  holdings,
  instruments,
  canWrite,
  onAdd,
}: PositionsSectionProps) {
  const { t } = useTranslation()
  const nonEmpty = (holdings ?? []).filter(
    (state) =>
      state.holdings.length > 0 ||
      (countsCash(accounts, state.account_id) && Number(state.cash) !== 0),
  )

  return (
    <Card title={t('holdings.positions.title')} description={t('holdings.positions.description')}>
      {holdings === null ? (
        <p role="status" className="text-sm text-sf-text-muted">
          {t('common.loading')}
        </p>
      ) : null}
      {holdings && nonEmpty.length === 0 ? (
        <p className="text-sm text-sf-text-muted">{t('holdings.positions.empty')}</p>
      ) : null}
      {nonEmpty.map((state) => {
        const accountClosed = isAccountClosed(accounts, state.account_id)
        return (
          <section key={state.account_id} className="mt-5 first:mt-0">
            <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
              <h3 className="font-heading text-base font-semibold">
                {accountName(accounts, state.account_id)}
              </h3>
              <p className="text-sm text-sf-text-muted">
                {countsCash(accounts, state.account_id)
                  ? t('holdings.positions.cashValue', {
                      cash: formatMoney(state.cash, state.currency),
                      realized: formatMoney(state.realized, state.currency),
                    })
                  : t('holdings.positions.realizedValue', {
                      realized: formatMoney(state.realized, state.currency),
                    })}
              </p>
            </div>
            {state.holdings.length === 0 ? (
              <p className="mt-1 text-sm text-sf-text-muted">
                {t('holdings.positions.noHoldings')}
              </p>
            ) : (
              <div className="mt-2 overflow-x-auto">
                <table className="w-full border-collapse text-sm">
                  <thead>
                    <tr className="text-left text-xs text-sf-text-muted">
                      <th scope="col" className="py-2 pr-4 font-medium">
                        {t('holdings.positions.instrument')}
                      </th>
                      <th scope="col" className="py-2 pr-4 text-right font-medium">
                        {t('holdings.positions.quantity')}
                      </th>
                      <th scope="col" className="py-2 pr-4 text-right font-medium">
                        {t('holdings.positions.averageCost')}
                      </th>
                      <th scope="col" className="py-2 pr-4 text-right font-medium">
                        {t('holdings.positions.price')}
                      </th>
                      <th scope="col" className="py-2 text-right font-medium">
                        {t('holdings.positions.value')}
                      </th>
                      {canWrite ? (
                        <th scope="col" className="py-2 text-right font-medium">
                          <span className="sr-only">{t('holdings.positions.actions')}</span>
                        </th>
                      ) : null}
                    </tr>
                  </thead>
                  <tbody>
                    {state.holdings.map((holding) => {
                      const instrument = instruments.get(holding.instrument_id)
                      const price = instrument?.latest_price
                      const value = holdingValue(holding, instrument)
                      return (
                        <tr
                          key={holding.instrument_id}
                          className="border-t border-sf-divider align-top"
                        >
                          <td className="max-w-56 py-2 pr-4 break-words">
                            <Link
                              to={`/holdings/${holding.instrument_id}`}
                              className="no-underline"
                            >
                              {instrument?.name ?? `#${holding.instrument_id}`}
                            </Link>
                          </td>
                          <td className="py-2 pr-4 text-right whitespace-nowrap">
                            {formatQuantity(holding.quantity)}
                          </td>
                          <td className="py-2 pr-4 text-right whitespace-nowrap">
                            {formatMoney(holding.average_cost, state.currency)}
                          </td>
                          <td className="py-2 pr-4 text-right whitespace-nowrap">
                            {price ? (
                              <>
                                {formatMoney(price.close, price.currency)}
                                <span className="block text-xs text-sf-text-muted">
                                  {t('holdings.positions.priceDate', {
                                    date: formatDate(price.date),
                                  })}
                                  {price.stale ? (
                                    <span className="text-sf-loss">
                                      {` · ${t('holdings.positions.stale')}`}
                                    </span>
                                  ) : null}
                                </span>
                              </>
                            ) : (
                              t('holdings.positions.noPrice')
                            )}
                          </td>
                          <td className="py-2 text-right whitespace-nowrap">
                            {value === null || !instrument
                              ? t('holdings.positions.noPrice')
                              : formatMoney(String(value), instrument.currency)}
                          </td>
                          {canWrite ? (
                            <td className="py-2 text-right">
                              {accountClosed ? null : (
                                <Button
                                  type="button"
                                  variant="ghost"
                                  aria-label={t('holdings.positions.addNamed', {
                                    name: instrument?.name ?? `#${holding.instrument_id}`,
                                    account: accountName(accounts, state.account_id),
                                  })}
                                  onClick={() =>
                                    onAdd({
                                      instrument: {
                                        id: holding.instrument_id,
                                        name: instrument?.name ?? `#${holding.instrument_id}`,
                                        currency: instrument?.currency ?? state.currency,
                                      },
                                      accountId: state.account_id,
                                    })
                                  }
                                >
                                  {t('holdings.transactions.add')}
                                </Button>
                              )}
                            </td>
                          ) : null}
                        </tr>
                      )
                    })}
                  </tbody>
                </table>
              </div>
            )}
          </section>
        )
      })}
    </Card>
  )
}
