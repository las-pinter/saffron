import { describe, expect, it } from 'vitest'
import { rangeDates } from './performance'

describe('rangeDates', () => {
  it('clamps a month shift to the target month', () => {
    expect(rangeDates('1M', '2026-03-31')).toEqual({ from: '2026-02-28', to: '2026-03-31' })
  })

  it('clamps a leap day in a year shift', () => {
    expect(rangeDates('1Y', '2028-02-29')).toEqual({ from: '2027-02-28', to: '2028-02-29' })
  })
})
