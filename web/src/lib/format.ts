/** Dates as the interface shows them, through Intl so every locale works. */

/** Today's date in the browser's own time zone, as YYYY-MM-DD. */
export function todayIso(): string {
  const now = new Date()
  const local = new Date(now.getTime() - now.getTimezoneOffset() * 60_000)
  return local.toISOString().slice(0, 10)
}

/** A decimal text as a percentage, signed unless zero. */
export function formatPercent(text: string | null | undefined, digits = 2): string {
  if (text === null || text === undefined || text === '') return '—'
  const value = Number(text)
  if (!Number.isFinite(value)) return text
  return new Intl.NumberFormat(undefined, {
    style: 'percent',
    maximumFractionDigits: digits,
    signDisplay: 'exceptZero',
  }).format(value / 100)
}

/** A decimal text as a difference in percentage points, signed unless zero. */
export function formatPoints(text: string | null | undefined, digits = 2): string {
  if (text === null || text === undefined || text === '') return '—'
  const value = Number(text)
  if (!Number.isFinite(value)) return text
  const number = new Intl.NumberFormat(undefined, {
    maximumFractionDigits: digits,
    signDisplay: 'exceptZero',
  }).format(value)
  return `${number} pp`
}

/** A decimal text as a share, without a sign. */
export function formatShare(text: string | null | undefined, digits = 2): string {
  if (text === null || text === undefined || text === '') return '—'
  const value = Number(text)
  if (!Number.isFinite(value)) return text
  return new Intl.NumberFormat(undefined, {
    style: 'percent',
    maximumFractionDigits: digits,
  }).format(value / 100)
}

/** A stored drawdown (positive) as the fall it is, signed as a loss. */
export function formatDrawdown(text: string | null | undefined): string {
  if (text === null || text === undefined || text === '') return '—'
  const value = Number(text)
  if (!Number.isFinite(value)) return text
  return formatPercent(String(-Math.abs(value)))
}

/** A score from 0 to 100 as a whole number, without a unit. */
export function formatScore(text: string | null | undefined): string {
  if (text === null || text === undefined || text === '') return '—'
  const value = Number(text)
  if (!Number.isFinite(value)) return text
  return new Intl.NumberFormat(undefined, { maximumFractionDigits: 0 }).format(value)
}

/** A calendar day (YYYY-MM-DD) in the interface's locale. */
export function formatDate(day: string): string {
  const [year = Number.NaN, month = Number.NaN, date = Number.NaN] = day.split('-').map(Number)
  if (!Number.isInteger(year) || !Number.isInteger(month) || !Number.isInteger(date)) return day
  return new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' }).format(
    new Date(year, month - 1, date),
  )
}

/** An instant as the browser's calendar day, so a UTC timestamp is not a day early. */
export function formatInstantDay(iso: string): string {
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return iso.slice(0, 10)
  return new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' }).format(date)
}

/** The time of an instant, without its day. */
export function formatTime(iso: string): string {
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return iso
  return new Intl.DateTimeFormat(undefined, { timeStyle: 'short' }).format(date)
}

export function formatDateTime(iso: string): string {
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return iso
  return new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' }).format(
    date,
  )
}
