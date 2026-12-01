/** Geometry for the inline SVG charts; every path is laid out in one viewBox. */

export interface Point {
  date: string
  value: number
}

/** A dated series that is compared against the others. */
export interface DatedSeries {
  points: Point[]
}

/** The first day the first series holds a value; earlier days have nothing to index. */
function baseline(series: DatedSeries[]): string | null {
  return series[0]?.points.find((point) => point.value !== 0)?.date ?? null
}

/**
 * Each series from the shared baseline, indexed to 100 at its first value there.
 * Leading zero days are dropped, so the lines start together rather than jumping.
 */
export function alignedPoints(series: DatedSeries[]): Point[][] {
  const start = baseline(series)
  return series.map((line) => {
    const kept = start === null ? line.points : line.points.filter((point) => point.date >= start)
    const first = kept.find((point) => point.value !== 0)?.value ?? 0
    if (first === 0) return kept
    return kept.map((point) => ({ date: point.date, value: (point.value / first) * 100 }))
  })
}

/** The smallest and largest value over every series. */
export function bounds(series: number[][]): { min: number; max: number } {
  const values = series.flat().filter((value) => Number.isFinite(value))
  if (values.length === 0) return { min: 0, max: 1 }
  const min = Math.min(...values)
  const max = Math.max(...values)
  return min === max ? { min, max: min + 1 } : { min, max }
}

/** The day `date` as a share of the span from `start` to `end`. */
export function dayFraction(date: string, start: string, end: string): number {
  const from = Date.parse(`${start}T00:00:00Z`)
  const to = Date.parse(`${end}T00:00:00Z`)
  const day = Date.parse(`${date}T00:00:00Z`)
  if (!Number.isFinite(from) || !Number.isFinite(to) || !Number.isFinite(day) || to === from) {
    return 0
  }
  return Math.min(1, Math.max(0, (day - from) / (to - from)))
}

/** The same dated line closed against the baseline, for an area fill. */
export function dateAreaPath(
  points: Point[],
  min: number,
  max: number,
  start: string,
  end: string,
  width = 1000,
  height = 240,
): string {
  const line = dateLinePath(points, min, max, start, end, width, height)
  return line === '' ? '' : `${line} L${width} ${height} L0 ${height} Z`
}

/** A line whose points sit at their dates between `start` and `end`. */
export function dateLinePath(
  points: Point[],
  min: number,
  max: number,
  start: string,
  end: string,
  width = 1000,
  height = 240,
): string {
  if (points.length === 0) return ''
  const span = max - min || 1
  return points
    .map((point, index) => {
      const x = (dayFraction(point.date, start, end) * width).toFixed(1)
      const y = (height - ((point.value - min) / span) * height).toFixed(1)
      return `${index === 0 ? 'M' : 'L'}${x} ${y}`
    })
    .join(' ')
}
