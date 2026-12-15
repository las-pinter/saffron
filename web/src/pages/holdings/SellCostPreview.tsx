import { useTranslation } from 'react-i18next'
import { ErrorText } from '@/components/Feedback'
import { formatDate } from '@/lib/format'
import { useSellCost } from '@/lib/useSellCost'
import { SellCostFigures } from '@/pages/holding/SellCostFigures'

interface Props {
  portfolioId: number
  instrumentId: number
  accountId: number
  quantity: string
  price: string
  fee: string
  /** The day the form would record, so the preview can say it prices today. */
  day: string
  /** A row in another currency cannot be priced from the account's currency. */
  otherCurrency: boolean
}

/** What the sale being entered would cost, priced for the run day. */
export function SellCostPreview({
  portfolioId,
  instrumentId,
  accountId,
  quantity,
  price,
  fee,
  day,
  otherCurrency,
}: Props) {
  const { t } = useTranslation()
  const { ready, cost, error } = useSellCost({
    portfolioId,
    instrumentId,
    accountId,
    quantity,
    price,
    fee,
    blocked: otherCurrency,
  })

  return (
    <section
      aria-label={t('holdings.transactions.sellCostTitle')}
      className="rounded-lg border border-sf-divider p-3"
    >
      <h3 className="text-sm font-semibold">{t('holdings.transactions.sellCostTitle')}</h3>
      {otherCurrency ? (
        <p className="mt-1 text-sm text-sf-text-muted">
          {t('holdings.transactions.sellCostCurrency')}
        </p>
      ) : error ? (
        <ErrorText>{error}</ErrorText>
      ) : (
        <div aria-live="polite">
          {cost === null ? (
            <p role={ready ? 'status' : undefined} className="mt-1 text-sm text-sf-text-muted">
              {ready ? t('common.loading') : t('holdings.transactions.sellCostPrompt')}
            </p>
          ) : (
            <>
              <p className="mt-1 text-xs text-sf-text-muted">
                {day === '' || day === cost.day
                  ? t('holding.sellCost.pricedFor', { date: formatDate(cost.day) })
                  : t('holding.sellCost.pricedOnAnotherDay', {
                      priced: formatDate(cost.day),
                      date: formatDate(day),
                    })}
              </p>
              <SellCostFigures cost={cost} />
            </>
          )}
        </div>
      )}
    </section>
  )
}
