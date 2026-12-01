import { useTranslation } from 'react-i18next'
import { RANGES, type Range } from '@/lib/performance'

/** The chart range as toggle buttons, as the design guide draws them. */
export function RangePicker({
  value,
  onChange,
}: {
  value: Range
  onChange: (range: Range) => void
}) {
  const { t } = useTranslation()

  return (
    <div role="group" aria-label={t('overview.range')} className="flex flex-wrap gap-1.5">
      {RANGES.map((range) => (
        <button
          key={range}
          type="button"
          aria-pressed={range === value}
          onClick={() => onChange(range)}
          className={`min-h-11 rounded-lg border px-3 text-sm ${
            range === value
              ? 'border-sf-text bg-sf-accent font-semibold text-sf-on-accent'
              : 'border-sf-border bg-sf-surface text-sf-text-secondary hover:text-foreground'
          }`}
        >
          {t(`rangeLabel.${range}`)}
        </button>
      ))}
    </div>
  )
}
