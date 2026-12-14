import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { ErrorText } from '@/components/Feedback'
import { Field, SelectField } from '@/components/Field'
import { accountName, type Account, type AccountHoldings } from '@/lib/book'
import { formatDate } from '@/lib/format'
import { useSellCost } from '@/lib/useSellCost'
import { SellCostFigures } from './SellCostFigures'

interface Props {
  portfolioId: number
  instrumentId: number
  accounts: Account[] | null
  /** The account states that hold this instrument. */
  lots: AccountHoldings[]
  /** The newest close the page knows, with the currency it is in. */
  latest: { close: string; currency: string } | null
}

/** What selling some units of this holding would cost in tax and fees. */
export function SellCostSection({ portfolioId, instrumentId, accounts, lots, latest }: Props) {
  const { t } = useTranslation()
  const holdingOf = (id: number) =>
    lots
      .find((state) => state.account_id === id)
      ?.holdings.find((row) => row.instrument_id === instrumentId)
  const currencyOf = (id: number) => accounts?.find((row) => row.id === id)?.currency ?? ''
  // A price in another currency would be read as the account's, so it stays out.
  const priceFor = (currency: string) =>
    latest !== null && latest.currency === currency ? latest.close : ''
  const first = lots[0]?.account_id ?? 0
  const [accountId, setAccountId] = useState(first)
  const [quantity, setQuantity] = useState(holdingOf(first)?.quantity ?? '')
  const [price, setPrice] = useState(priceFor(currencyOf(first)))
  const [fee, setFee] = useState('')

  const currency = currencyOf(accountId)
  const { ready, cost, error } = useSellCost({
    portfolioId,
    instrumentId,
    accountId,
    quantity,
    price,
    fee,
  })

  function changeAccount(id: number) {
    setAccountId(id)
    setQuantity(holdingOf(id)?.quantity ?? '')
    setPrice(priceFor(currencyOf(id)))
    setFee('')
  }

  return (
    <Card title={t('holding.sellCost.title')} description={t('holding.sellCost.description')}>
      {lots.length === 0 ? (
        <p className="text-sm text-sf-text-muted">{t('holding.sellCost.notHeld')}</p>
      ) : (
        <div className="space-y-3">
          {lots.length > 1 ? (
            <SelectField
              label={t('holding.sellCost.account')}
              name="sell-cost-account"
              value={accountId}
              onChange={(event) => changeAccount(Number(event.target.value))}
            >
              {lots.map((state) => (
                <option key={state.account_id} value={state.account_id}>
                  {accountName(accounts, state.account_id)} ({state.currency})
                </option>
              ))}
            </SelectField>
          ) : (
            <p className="text-sm text-sf-text-muted">
              {t('holding.sellCost.inAccount', { account: accountName(accounts, accountId) })}
            </p>
          )}
          <div className="grid gap-3 sm:grid-cols-3">
            <Field
              label={t('holding.sellCost.quantity')}
              name="sell-cost-quantity"
              inputMode="decimal"
              value={quantity}
              onChange={(event) => setQuantity(event.target.value)}
            />
            <Field
              label={t('holding.sellCost.price', { currency })}
              name="sell-cost-price"
              inputMode="decimal"
              value={price}
              onChange={(event) => setPrice(event.target.value)}
            />
            <Field
              label={t('holding.sellCost.feeField', { currency })}
              name="sell-cost-fee"
              inputMode="decimal"
              value={fee}
              onChange={(event) => setFee(event.target.value)}
            />
          </div>
          {ready ? null : (
            <p className="text-sm text-sf-text-muted">{t('holding.sellCost.prompt')}</p>
          )}
          {error ? <ErrorText>{error}</ErrorText> : null}
          <div aria-live="polite">
            {cost ? <SellCostFigures cost={cost} /> : null}
            {cost ? (
              <p className="text-xs text-sf-text-muted">
                {t('holding.sellCost.pricedFor', { date: formatDate(cost.day) })}
              </p>
            ) : null}
          </div>
          {ready && cost === null && error === null ? (
            <p role="status" className="text-sm text-sf-text-muted">
              {t('common.loading')}
            </p>
          ) : null}
        </div>
      )}
    </Card>
  )
}
