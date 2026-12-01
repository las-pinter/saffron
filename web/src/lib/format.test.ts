import { describe, expect, it } from 'vitest'
import { formatDrawdown, formatPercent, formatScore } from './format'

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
