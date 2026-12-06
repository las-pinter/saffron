import { describe, expect, it } from 'vitest'
import {
  formatDate,
  formatDateTime,
  formatDrawdown,
  formatInstantDay,
  formatPercent,
  formatScore,
  formatTime,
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

describe('formatScore', () => {
  it('shows a fit score as a whole number without a unit', () => {
    expect(formatScore('85.4')).toBe('85')
    expect(formatScore(null)).toBe('—')
    expect(formatScore('n/a')).toBe('n/a')
  })
})
