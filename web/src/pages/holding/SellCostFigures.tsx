import { useTranslation } from 'react-i18next'
import { formatMoney, formatQuantity } from '@/lib/book'
import { formatDate } from '@/lib/format'
import type { SellCost } from '@/lib/sellCost'

/** The figures of one simulated sale, shared by the holding card and the form. */
export function SellCostFigures({ cost }: { cost: SellCost }) {
  const { t } = useTranslation()
  // A negative marginal tax lowers the year's tax; the label says so.
  const lowers = cost.tax.startsWith('-')
  const tax = lowers ? cost.tax.slice(1) : cost.tax

  return (
    <div className="mt-2 space-y-3">
      <dl className="grid grid-cols-2 gap-x-6 gap-y-3 text-sm sm:grid-cols-3">
        <Figure
          label={t('holding.sellCost.gross')}
          value={formatMoney(cost.gross, cost.currency)}
        />
        <Figure label={t('holding.sellCost.fee')} value={formatMoney(cost.fee, cost.currency)} />
        <Figure
          label={t('holding.sellCost.actualCost')}
          value={formatMoney(cost.actual_cost, cost.currency)}
        />
        <Figure
          label={t('holding.sellCost.deemedCost')}
          value={formatMoney(cost.deemed_cost, cost.currency)}
        />
        <Figure label={t('holding.sellCost.gain')} value={formatMoney(cost.gain, cost.currency)} />
        <Figure
          label={lowers ? t('holding.sellCost.lowersTax') : t('holding.sellCost.addsTax')}
          value={formatMoney(tax, cost.currency)}
        />
        <Figure
          label={t('holding.sellCost.roomBefore')}
          value={formatMoney(cost.room_before, cost.currency)}
        />
        <Figure
          label={t('holding.sellCost.roomAfter')}
          value={formatMoney(cost.room_after, cost.currency)}
        />
        <Figure
          label={t('holding.sellCost.rule')}
          value={t(`holding.sellCost.ruleName.${cost.rule}`, { defaultValue: cost.rule })}
        />
      </dl>
      {cost.excluded ? (
        <p className="text-sm text-sf-text-muted">{t('holding.sellCost.excluded')}</p>
      ) : null}
      {cost.lots.length === 0 ? null : (
        <section aria-label={t('holding.sellCost.lotsTitle')}>
          <h3 className="text-xs text-sf-text-muted">{t('holding.sellCost.lotsTitle')}</h3>
          <ul className="mt-1 space-y-1 text-sm">
            {cost.lots.map((lot, index) => (
              <li key={`${lot.acquired}:${index.toString()}`}>
                {t('holding.sellCost.lot', {
                  quantity: formatQuantity(lot.quantity),
                  date: formatDate(lot.acquired),
                  cost: formatMoney(lot.unit_cost, cost.currency),
                })}
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  )
}

/** One labelled figure. */
function Figure({ label, value }: { label: string; value: string }) {
  return (
    <div>
      <dt className="text-xs text-sf-text-muted">{label}</dt>
      <dd className="mt-0.5 font-semibold">{value}</dd>
    </div>
  )
}
