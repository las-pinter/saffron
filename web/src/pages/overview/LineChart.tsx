import { alignedPoints, bounds, dateAreaPath, dateLinePath, type Point } from '@/lib/chart'

interface LineSeries {
  label: string
  points: Point[]
  dashed?: boolean
  area?: boolean
}

interface LineChartProps {
  series: LineSeries[]
  /** The text alternative; the chart itself is decoration. */
  label: string
}

/** Two or more series as an inline SVG, each indexed to 100 on the shared baseline. */
export function LineChart({ series, label }: LineChartProps) {
  const aligned = alignedPoints(series)
  const lines = series.map((line, index) => ({ ...line, points: aligned[index] ?? [] }))
  const dates = lines.flatMap((line) => line.points.map((point) => point.date)).sort()
  const start = dates[0] ?? ''
  const end = dates[dates.length - 1] ?? ''
  const { min, max } = bounds(lines.map((line) => line.points.map((point) => point.value)))

  return (
    <svg
      role="img"
      aria-label={label}
      viewBox="0 0 1000 240"
      preserveAspectRatio="none"
      className="h-56 w-full"
    >
      <path d="M0 60 H1000 M0 120 H1000 M0 180 H1000" className="stroke-sf-divider" fill="none" />
      {lines.map((line) => (
        <g key={line.label}>
          {line.area ? (
            <path
              d={dateAreaPath(line.points, min, max, start, end)}
              className="fill-sf-accent/10"
              stroke="none"
            />
          ) : null}
          <path
            d={dateLinePath(line.points, min, max, start, end)}
            fill="none"
            className={line.dashed ? 'stroke-sf-text-muted' : 'stroke-sf-accent-strong'}
            strokeWidth={line.dashed ? 1.5 : 2.5}
            strokeDasharray={line.dashed ? '5 5' : undefined}
            vectorEffect="non-scaling-stroke"
          />
        </g>
      ))}
    </svg>
  )
}
