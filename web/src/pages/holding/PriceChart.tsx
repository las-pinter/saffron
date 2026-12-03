import { useId } from 'react'
import { useTranslation } from 'react-i18next'
import { formatMoney } from '@/lib/book'
import { axisTicks, bounds, dateLinePath, dayFraction } from '@/lib/chart'
import { formatAxisTick, formatDate } from '@/lib/format'
import { useChartReadout } from '@/lib/useChartReadout'

interface PriceChartProps {
  points: { date: string; value: number }[]
  /** The average cost per unit, when it is quoted in the price's currency. */
  averageCost: number | null
  /** The days the instrument was bought on. */
  buys: string[]
  /** The currency the prices are quoted in. */
  currency: string
  /** The text alternative; the chart itself is decoration. */
  label: string
}

const WIDTH = 1000
const HEIGHT = 240

/** A price line with the average-cost line and the days of the buys marked. */
export function PriceChart({ points, averageCost, buys, currency, label }: PriceChartProps) {
  const { t } = useTranslation()
  const readoutId = useId()
  const start = points[0]?.date ?? ''
  const end = points[points.length - 1]?.date ?? ''
  const {
    plot,
    current,
    xFraction,
    alignment,
    onKeyDown,
    onFocus,
    onPointerMove,
    onPointerDown,
    onPointerLeave,
  } = useChartReadout(points, start, end)
  if (points.length === 0) return null
  const values = points.map((point) => point.value)
  const withCost = averageCost === null ? values : [...values, averageCost]
  const { min, max } = bounds([withCost])
  const span = max - min || 1
  const ticks = axisTicks(min, max)
  const step = ticks.length > 1 ? (ticks[1] ?? min) - (ticks[0] ?? min) : span
  const y = (value: number) => HEIGHT - ((value - min) / span) * HEIGHT
  const line = dateLinePath(points, min, max, start, end, WIDTH, HEIGHT)
  const costY = averageCost === null ? null : y(averageCost)

  // A buy sits on the last close on or before its day; one marker per day.
  const markers = [...new Set(buys)].flatMap((date) => {
    const before = points.filter((point) => point.date <= date)
    const point = before[before.length - 1]
    if (!point) return []
    return [
      {
        date,
        x: dayFraction(date, start, end) * WIDTH,
        y: y(point.value),
      },
    ]
  })

  return (
    <div>
      <div className="flex gap-2">
        <div className="relative h-60 w-16 shrink-0" aria-hidden="true">
          {ticks.map((tick) => (
            <span
              key={tick}
              className="absolute right-0 -translate-y-1/2 text-[10px] whitespace-nowrap text-sf-text-muted tabular-nums"
              style={{ top: `${((y(tick) / HEIGHT) * 100).toString()}%` }}
            >
              {formatAxisTick(tick, step)}
            </span>
          ))}
        </div>
        <div
          ref={plot}
          data-testid="price-chart-plot"
          role="group"
          tabIndex={0}
          aria-label={label}
          aria-describedby={current === null ? undefined : readoutId}
          aria-keyshortcuts="ArrowLeft ArrowRight Home End"
          className="relative min-w-0 flex-1 rounded focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sf-accent"
          onKeyDown={onKeyDown}
          onFocus={onFocus}
          onPointerMove={onPointerMove}
          onPointerDown={onPointerDown}
          onPointerLeave={onPointerLeave}
        >
          <svg
            aria-hidden="true"
            viewBox={`0 0 ${WIDTH} ${HEIGHT}`}
            preserveAspectRatio="none"
            className="h-60 w-full"
          >
            {ticks.map((tick) => (
              <path
                key={tick}
                d={`M0 ${y(tick).toFixed(1)} H${WIDTH}`}
                className="stroke-sf-divider"
                fill="none"
              />
            ))}
            {costY === null ? null : (
              <path
                d={`M0 ${costY.toFixed(1)} H${WIDTH}`}
                className="stroke-sf-accent"
                strokeWidth={1.5}
                strokeDasharray="6 5"
                vectorEffect="non-scaling-stroke"
              />
            )}
            <path
              d={line}
              fill="none"
              className="stroke-sf-text"
              strokeWidth={2}
              vectorEffect="non-scaling-stroke"
            />
            {markers.map((marker) => (
              // A zero-length round-capped stroke stays a dot when the box is stretched.
              <path
                key={marker.date}
                d={`M${marker.x.toFixed(1)} ${marker.y.toFixed(1)} h0`}
                fill="none"
                strokeWidth={10}
                strokeLinecap="round"
                vectorEffect="non-scaling-stroke"
                className="stroke-sf-gain"
              />
            ))}
            {current === null ? null : (
              <>
                <path
                  d={`M${(xFraction * WIDTH).toFixed(1)} 0 V${HEIGHT}`}
                  className="stroke-sf-text-muted/50"
                  fill="none"
                  strokeWidth={1}
                  strokeDasharray="4 4"
                  vectorEffect="non-scaling-stroke"
                />
                <path
                  d={`M${(xFraction * WIDTH).toFixed(1)} ${y(current.value).toFixed(1)} h0`}
                  fill="none"
                  strokeWidth={9}
                  strokeLinecap="round"
                  vectorEffect="non-scaling-stroke"
                  className="stroke-sf-text"
                />
              </>
            )}
          </svg>
          {current === null ? null : (
            <div
              id={readoutId}
              data-testid="price-chart-readout"
              role="status"
              aria-live="polite"
              aria-atomic="true"
              className={`pointer-events-none absolute top-1 z-10 rounded-lg border border-sf-border bg-sf-surface px-2.5 py-2 text-xs shadow-lg ${alignment}`}
              style={{ left: `${(xFraction * 100).toString()}%` }}
            >
              <p className="font-semibold whitespace-nowrap">{formatDate(current.date)}</p>
              <dl className="mt-1 space-y-0.5">
                <div className="flex items-center gap-2 whitespace-nowrap">
                  <dt className="text-sf-text-secondary">{t('holding.legendPrice')}</dt>
                  <dd className="ml-auto font-semibold tabular-nums">
                    {formatMoney(String(current.value), currency)}
                  </dd>
                </div>
                {averageCost === null ? null : (
                  <div className="flex items-center gap-2 whitespace-nowrap">
                    <dt className="text-sf-text-secondary">{t('holding.legendAverageCost')}</dt>
                    <dd className="ml-auto tabular-nums">
                      {formatMoney(String(averageCost), currency)}
                    </dd>
                  </div>
                )}
              </dl>
            </div>
          )}
        </div>
      </div>
      <div
        aria-hidden="true"
        className="mt-1 flex justify-between pl-18 text-[10px] text-sf-text-muted"
      >
        <span>{formatDate(start)}</span>
        <span>{formatDate(end)}</span>
      </div>
    </div>
  )
}
