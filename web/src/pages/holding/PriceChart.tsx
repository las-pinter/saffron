import { bounds, dateLinePath, dayFraction } from '@/lib/chart'

interface PriceChartProps {
  points: { date: string; value: number }[]
  /** The average cost per unit, when it is quoted in the price's currency. */
  averageCost: number | null
  /** The days the instrument was bought on. */
  buys: string[]
  /** The text alternative; the chart itself is decoration. */
  label: string
}

/** A price line with the average-cost line and the days of the buys marked. */
export function PriceChart({ points, averageCost, buys, label }: PriceChartProps) {
  if (points.length === 0) return null
  const values = points.map((point) => point.value)
  const withCost = averageCost === null ? values : [...values, averageCost]
  const { min, max } = bounds([withCost])
  const height = 240
  const start = points[0]?.date ?? ''
  const end = points[points.length - 1]?.date ?? ''
  const line = dateLinePath(points, min, max, start, end, 1000, height)
  const costY =
    averageCost === null ? null : height - ((averageCost - min) / (max - min || 1)) * height

  // A buy sits on the last close on or before its day; one marker per day.
  const markers = [...new Set(buys)].flatMap((date) => {
    const before = points.filter((point) => point.date <= date)
    const point = before[before.length - 1]
    if (!point) return []
    return [
      {
        date,
        x: dayFraction(date, start, end) * 1000,
        y: height - ((point.value - min) / (max - min || 1)) * height,
      },
    ]
  })

  return (
    <svg
      role="img"
      aria-label={label}
      viewBox="0 0 1000 240"
      preserveAspectRatio="none"
      className="h-60 w-full"
    >
      <path d="M0 60 H1000 M0 120 H1000 M0 180 H1000" className="stroke-sf-divider" fill="none" />
      {costY === null ? null : (
        <path
          d={`M0 ${costY.toFixed(1)} H1000`}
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
    </svg>
  )
}
