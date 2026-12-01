import { describe, expect, it } from 'vitest'
import { alignedPoints, bounds, dateLinePath } from './chart'

describe('alignedPoints', () => {
  it('drops the days before the first series holds a value and starts both lines at 100', () => {
    const values = alignedPoints([
      {
        points: [
          { date: '2026-01-01', value: 0 },
          { date: '2026-02-01', value: 500 },
          { date: '2026-03-01', value: 550 },
        ],
      },
      {
        points: [
          { date: '2026-01-01', value: 100 },
          { date: '2026-02-01', value: 90 },
          { date: '2026-03-01', value: 99 },
        ],
      },
    ])

    const rounded = values.map((row) => row.map((point) => Math.round(point.value * 1000) / 1000))
    expect(rounded).toEqual([
      [100, 110],
      [100, 110],
    ])
  })
})

describe('chart geometry', () => {
  it('keeps equal bounds drawable', () => {
    const { min, max } = bounds([[5, 5]])
    expect(max).toBeGreaterThan(min)
  })

  it('places dated points at their dates', () => {
    const path = dateLinePath(
      [
        { date: '2026-01-01', value: 0 },
        { date: '2026-01-02', value: 1 },
        { date: '2026-01-11', value: 10 },
      ],
      0,
      10,
      '2026-01-01',
      '2026-01-11',
    )
    expect(path).toBe('M0.0 240.0 L100.0 216.0 L1000.0 0.0')
  })
})
