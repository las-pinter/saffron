import { useTranslation } from 'react-i18next'
import type { Direction } from '@/lib/ai'

/** The Buy, Hold, or Sell tag the design gives each call. */
export function CallTag({ direction }: { direction: Direction }) {
  const { t } = useTranslation()
  const tone =
    direction === 'buy'
      ? 'bg-sf-gain-soft text-sf-gain'
      : direction === 'sell'
        ? 'bg-sf-loss-soft text-sf-loss'
        : 'bg-sf-divider text-sf-text'
  return (
    <span className={`inline-block rounded-md px-2 py-0.5 text-xs font-semibold ${tone}`}>
      {t(`aiDesk.direction.${direction}`)}
    </span>
  )
}
