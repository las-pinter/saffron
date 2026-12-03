import { useId } from 'react'
import { useTranslation } from 'react-i18next'
import { formatMoney } from '@/lib/book'
import {
  axisTicks,
  bounds,
  dateAreaPath,
  dateLinePath,
  dayFraction,
  indexedPoints,
  pointOn,
  type Point,
} from '@/lib/chart'
import { formatAxisTick, formatDate, formatIndex } from '@/lib/format'
import { useChartReadout } from '@/lib/useChartReadout'

interface LineSeries {
  label: string
  points: Point[]
  dashed?: boolean
  area?: boolean
  /** The currency the raw values are in, when the line plots money. */
  currency?: string
}

interface LineChartProps {
  series: LineSeries[]
  /** The text alternative; the chart itself is decoration. */
  label: string
}

const WIDTH = 1000
const HEIGHT = 240

/** Two or more series as an inline SVG, each indexed to 100 on the shared baseline. */
export function LineChart({ series, label }: LineChartProps) {
  const { t } = useTranslation()
  const readoutId = useId()
  const aligned = indexedPoints(series)
  const lines = series.map((line, index) => ({ ...line, points: aligned[index] ?? [] }))
  const dates = lines.flatMap((line) => line.points.map((point) => point.date)).sort()
  const start = dates[0] ?? ''
  const end = dates[dates.length - 1] ?? ''
  const { min, max } = bounds(lines.map((line) => line.points.map((point) => point.value)))
  const span = max - min || 1
  const ticks = axisTicks(min, max)
  const step = ticks.length > 1 ? (ticks[1] ?? min) - (ticks[0] ?? min) : span
  const primary = lines.find((line) => line.points.length > 0)?.points ?? []
  const y = (value: number) => HEIGHT - ((value - min) / span) * HEIGHT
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
  } = useChartReadout(primary, start, end)

  return (
    <div>
      <div className="flex gap-2">
        <div className="relative h-56 w-14 shrink-0" aria-hidden="true">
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
          data-testid="line-chart-plot"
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
            className="h-56 w-full"
          >
            {ticks.map((tick) => (
              <path
                key={tick}
                d={`M0 ${y(tick).toFixed(1)} H${WIDTH}`}
                className="stroke-sf-divider"
                fill="none"
              />
            ))}
            {lines.map((line) => (
              <g key={line.label}>
                {line.area ? (
                  <path
                    d={dateAreaPath(line.points, min, max, start, end, WIDTH, HEIGHT)}
                    className="fill-sf-accent/10"
                    stroke="none"
                  />
                ) : null}
                <path
                  d={dateLinePath(line.points, min, max, start, end, WIDTH, HEIGHT)}
                  fill="none"
                  className={line.dashed ? 'stroke-sf-text-muted' : 'stroke-sf-accent-strong'}
                  strokeWidth={line.dashed ? 1.5 : 2.5}
                  strokeDasharray={line.dashed ? '5 5' : undefined}
                  vectorEffect="non-scaling-stroke"
                />
              </g>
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
                {lines.map((line) => {
                  const point = pointOn(line.points, current.date)
                  if (point === null) return null
                  // A zero-length round-capped stroke stays a dot when the box is stretched.
                  return (
                    <path
                      key={line.label}
                      d={`M${(dayFraction(point.date, start, end) * WIDTH).toFixed(1)} ${y(point.value).toFixed(1)} h0`}
                      fill="none"
                      strokeWidth={9}
                      strokeLinecap="round"
                      vectorEffect="non-scaling-stroke"
                      className={line.dashed ? 'stroke-sf-text-muted' : 'stroke-sf-accent-strong'}
                    />
                  )
                })}
              </>
            )}
          </svg>
          {current === null ? null : (
            <div
              id={readoutId}
              data-testid="line-chart-readout"
              role="status"
              aria-live="polite"
              aria-atomic="true"
              className={`pointer-events-none absolute top-1 z-10 rounded-lg border border-sf-border bg-sf-surface px-2.5 py-2 text-xs shadow-lg ${alignment}`}
              style={{ left: `${(xFraction * 100).toString()}%` }}
            >
              <p className="font-semibold whitespace-nowrap">{formatDate(current.date)}</p>
              <ul className="mt-1 space-y-0.5">
                {lines.map((line) => {
                  const point = pointOn(line.points, current.date)
                  if (point === null) return null
                  return (
                    <li key={line.label} className="flex items-center gap-2 whitespace-nowrap">
                      <span
                        aria-hidden="true"
                        className={
                          line.dashed
                            ? 'w-3 border-t-2 border-dashed border-sf-text-muted'
                            : 'h-0.5 w-3 bg-sf-accent-strong'
                        }
                      />
                      <span className="text-sf-text-secondary">{line.label}</span>
                      <span className="ml-auto font-semibold tabular-nums">
                        {line.currency
                          ? formatMoney(String(point.raw), line.currency)
                          : formatIndex(point.value)}
                      </span>
                      {line.currency ? (
                        <span className="text-sf-text-muted tabular-nums">
                          {t('overview.indexLabel', { index: formatIndex(point.value) })}
                        </span>
                      ) : null}
                    </li>
                  )
                })}
              </ul>
            </div>
          )}
        </div>
      </div>
      <div
        aria-hidden="true"
        className="mt-1 flex justify-between pl-16 text-[10px] text-sf-text-muted"
      >
        <span>{formatDate(start)}</span>
        <span>{formatDate(end)}</span>
      </div>
    </div>
  )
}
