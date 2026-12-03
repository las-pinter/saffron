import { useRef, useState, type KeyboardEvent, type PointerEvent, type RefObject } from 'react'
import { dayFraction, nearestPointIndex, type Point } from './chart'

/** Where the readout sits in the plot at its point. */
function alignmentAt(fraction: number): string {
  if (fraction < 0.25) return 'translate-x-0'
  if (fraction > 0.75) return '-translate-x-full'
  return '-translate-x-1/2'
}

/** The hover, tap, and keyboard state one chart readout needs. */
export interface ChartReadout<T extends Point> {
  plot: RefObject<HTMLDivElement | null>
  current: T | null
  /** The selected point's place across the plot, from 0 to 1. */
  xFraction: number
  alignment: string
  onKeyDown: (event: KeyboardEvent<HTMLDivElement>) => void
  onFocus: () => void
  onPointerMove: (event: PointerEvent<HTMLDivElement>) => void
  onPointerDown: (event: PointerEvent<HTMLDivElement>) => void
  onPointerLeave: (event: PointerEvent<HTMLDivElement>) => void
}

/**
 * One point selected by pointer, tap, or arrow keys drawn from `points`, so the
 * plotted values are reachable without a mouse.
 */
export function useChartReadout<T extends Point>(
  points: T[],
  start: string,
  end: string,
): ChartReadout<T> {
  const plot = useRef<HTMLDivElement>(null)
  const [hover, setHover] = useState<number | null>(null)
  const current = hover === null ? null : (points[hover] ?? null)
  const xFraction = current === null ? 0 : dayFraction(current.date, start, end)
  const alignment = alignmentAt(xFraction)

  /** Places the readout on the point nearest the pointer's horizontal position. */
  function pointAt(clientX: number) {
    const box = plot.current?.getBoundingClientRect()
    if (!box || box.width === 0 || points.length === 0) return
    const fraction = Math.min(1, Math.max(0, (clientX - box.left) / box.width))
    setHover(nearestPointIndex(points, fraction, start, end))
  }

  /** Moves the readout from the keyboard, so the plotted values need no pointer. */
  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (points.length === 0) return
    const at = hover ?? points.length - 1
    let next: number
    if (event.key === 'ArrowRight') next = Math.min(points.length - 1, at + 1)
    else if (event.key === 'ArrowLeft') next = Math.max(0, at - 1)
    else if (event.key === 'Home') next = 0
    else if (event.key === 'End') next = points.length - 1
    else return
    event.preventDefault()
    setHover(next)
  }

  function onPointerLeave(event: PointerEvent<HTMLDivElement>) {
    // A lifted finger leaves too; keep the readout until the next tap.
    if (event.pointerType === 'touch') return
    // A focused plot keeps its readout for the keyboard.
    if (document.activeElement === plot.current) return
    setHover(null)
  }

  return {
    plot,
    current,
    xFraction,
    alignment,
    onKeyDown,
    onFocus: () => {
      if (hover === null && points.length > 0) setHover(points.length - 1)
    },
    onPointerMove: (event) => pointAt(event.clientX),
    onPointerDown: (event) => pointAt(event.clientX),
    onPointerLeave,
  }
}
