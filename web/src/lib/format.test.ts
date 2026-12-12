import { describe, expect, it } from 'vitest'
import {
  formatDate,
  formatDateTime,
  formatDrawdown,
  formatInstantDay,
  formatPercent,
  formatPointGap,
  formatScore,
  formatTime,
  parseDate,
} from './format'

describe('formatDate', () => {
  it('writes a calendar day as DD/MM/YYYY', () => {
    expect(formatDate('2026-12-04')).toBe('04/12/2026')
  })

  it('zero-pads a single-digit day and month', () => {
    expect(formatDate('2026-01-05')).toBe('05/01/2026')
  })

  it('leaves an unparsable day alone', () => {
    expect(formatDate('not a day')).toBe('not a day')
  })
})

describe('parseDate', () => {
  it('reads a zero-padded DD/MM/YYYY day as YYYY-MM-DD', () => {
    expect(parseDate('04/12/2026')).toBe('2026-12-04')
  })

  it('reads a single-digit day and month', () => {
    expect(parseDate('4/1/2026')).toBe('2026-01-04')
  })

  it('reads eight digits without separators', () => {
    expect(parseDate('04122026')).toBe('2026-12-04')
  })

  it('refuses a day the calendar does not have', () => {
    expect(parseDate('31/02/2026')).toBeNull()
  })

  it('refuses a partial or malformed day', () => {
    expect(parseDate('04/12')).toBeNull()
    expect(parseDate('04-12-2026')).toBeNull()
    expect(parseDate('')).toBeNull()
  })
})

describe('formatInstantDay', () => {
  it('writes the browser day of an instant as DD/MM/YYYY', () => {
    const noon = new Date(2026, 11, 4, 12, 0)
    expect(formatInstantDay(noon.toISOString())).toBe('04/12/2026')
  })

  it('zero-pads a January instant', () => {
    const noon = new Date(2026, 0, 5, 12, 0)
    expect(formatInstantDay(noon.toISOString())).toBe('05/01/2026')
  })
})

describe('formatDateTime', () => {
  it('puts the day first and the browser time after it', () => {
    const noon = new Date(2026, 11, 4, 12, 0)
    expect(formatDateTime(noon.toISOString())).toBe(`04/12/2026 ${formatTime(noon.toISOString())}`)
  })
})

describe('formatDrawdown', () => {
  it('shows a stored drawdown as the fall it is', () => {
    expect(formatDrawdown('4')).toBe(formatPercent('-4'))
    expect(formatDrawdown('-4')).toBe(formatPercent('-4'))
    expect(formatDrawdown(null)).toBe('—')
    expect(formatDrawdown('')).toBe('—')
    expect(formatDrawdown('n/a')).toBe('n/a')
  })
})

describe('formatPointGap', () => {
  it('writes a gap without a sign', () => {
    expect(formatPointGap('5')).toBe('5 pp')
    expect(formatPointGap('12.5')).toBe('12.5 pp')
  })

  it('keeps a negative gap visible', () => {
    expect(formatPointGap('-1.3')).toBe('-1.3 pp')
  })
})

describe('formatScore', () => {
  it('shows a fit score as a whole number without a unit', () => {
    expect(formatScore('85.4')).toBe('85')
    expect(formatScore(null)).toBe('—')
    expect(formatScore('n/a')).toBe('n/a')
  })
})
