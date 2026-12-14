import { formatPointGap, formatShare } from '@/lib/format'

/** The pill of each colour; a level the API does not name reads muted. */
export const TONE: Record<string, string> = {
  green: 'bg-sf-gain-soft text-sf-gain',
  amber: 'bg-sf-warn-soft text-sf-accent',
  red: 'bg-sf-loss-soft text-sf-loss',
}
/** The pill of a level with no colour of its own. */
export const NO_TONE = 'bg-sf-surface-sunken text-sf-text-muted'
/** No figure measures in this unit: percentage points, rather than a share. */
const POINTS: string = 'percentage_points'
/** The places the API decides a figure's colour at, so the number shown and the
 * colour can never disagree. Trailing zeros do not show. */
const PLACES = 4

/** `text` as the figure's own unit shows it. */
export function inUnit(text: string, unit: string): string {
  return unit === POINTS ? formatPointGap(text, PLACES) : formatShare(text, PLACES)
}
