/** Dates as the interface shows them: DD/MM/YYYY for a day, the locale for a time. */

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
  return points(text, digits, 'exceptZero')
}

/** A decimal text as a gap in percentage points, without a sign. */
export function formatPointGap(text: string | null | undefined, digits = 2): string {
  return points(text, digits, 'auto')
}

/** `text` in percentage points, with `signDisplay`. */
function points(
  text: string | null | undefined,
  digits: number,
  signDisplay: 'exceptZero' | 'auto',
): string {
  if (text === null || text === undefined || text === '') return '—'
  const value = Number(text)
  if (!Number.isFinite(value)) return text
  const number = new Intl.NumberFormat(undefined, {
    maximumFractionDigits: digits,
    signDisplay,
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

/** Days in DD/MM/YYYY; the decision is recorded in docs/design/DESIGN.md. */
const DAY = new Intl.DateTimeFormat('en-GB', {
  day: '2-digit',
  month: '2-digit',
  year: 'numeric',
})

/** A calendar day (YYYY-MM-DD) as DD/MM/YYYY; an unparsable day is left alone. */
export function formatDate(day: string): string {
  const [year = Number.NaN, month = Number.NaN, date = Number.NaN] = day.split('-').map(Number)
  if (!Number.isInteger(year) || !Number.isInteger(month) || !Number.isInteger(date)) return day
  return DAY.format(new Date(year, month - 1, date))
}

/**
 * A typed day as YYYY-MM-DD: DD/MM/YYYY, D/M/YYYY, or eight digits. An
 * impossible day (31/02/2026) and a partial one are null.
 */
export function parseDate(text: string): string | null {
  const parts =
    /^(\d{1,2})\/(\d{1,2})\/(\d{4})$/.exec(text.trim()) ??
    /^(\d{2})(\d{2})(\d{4})$/.exec(text.trim())
  if (parts === null) return null
  const [, dayText, monthText, yearText] = parts
  if (dayText === undefined || monthText === undefined || yearText === undefined) return null
  const day = Number(dayText)
  const month = Number(monthText)
  const year = Number(yearText)
  const date = new Date(year, month - 1, day)
  if (date.getFullYear() !== year || date.getMonth() !== month - 1 || date.getDate() !== day) {
    return null
  }
  return `${yearText}-${monthText.padStart(2, '0')}-${dayText.padStart(2, '0')}`
}

/** A date's day in the browser's own calendar, in the interface's day format. */
function localDay(date: Date): string {
  return DAY.format(date)
}

/** Whether a decimal text is above, below, or at zero. */
export function directionOf(value: string | null): 'up' | 'down' | 'flat' {
  if (value === null) return 'flat'
  const number = Number(value)
  if (!Number.isFinite(number) || number === 0) return 'flat'
  return number > 0 ? 'up' : 'down'
}

/** A plotted index value, one decimal. */
export function formatIndex(value: number): string {
  return new Intl.NumberFormat(undefined, { maximumFractionDigits: 1 }).format(value)
}

/** An axis tick, with the decimals its step needs and no trailing zeros. */
export function formatAxisTick(value: number, step: number): string {
  const decimals =
    Number.isFinite(step) && step > 0 ? Math.max(0, -Math.floor(Math.log10(step))) : 0
  return new Intl.NumberFormat(undefined, {
    maximumFractionDigits: Math.min(6, decimals),
  }).format(value)
}

/** An instant as the browser's calendar day, so a UTC timestamp is not a day early. */
export function formatInstantDay(iso: string): string {
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return iso.slice(0, 10)
  return localDay(date)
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
  return `${localDay(date)} ${formatTime(iso)}`
}
