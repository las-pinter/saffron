import { describe, expect, it } from 'vitest'
import { axisTicks, bounds, dateLinePath, indexedPoints, nearestPointIndex, pointOn } from './chart'

describe('indexedPoints', () => {
  it('drops the days before the first series holds a value and starts both lines at 100', () => {
    const values = indexedPoints([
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

describe('the value axis', () => {
  it('places round ticks inside the bounds', () => {
    expect(axisTicks(100, 110)).toEqual([100, 105, 110])
    expect(axisTicks(0, 1)).toEqual([0, 0.5, 1])
  })

  it('uses a step fine enough for a narrow range', () => {
    expect(axisTicks(100, 100.1)).toEqual([100, 100.05, 100.1])
  })
})

describe('the chart readout', () => {
  it('keeps the raw value behind an indexed point', () => {
    const indexed = indexedPoints([
      {
        points: [
          { date: '2026-01-01', value: 1000 },
          { date: '2026-02-01', value: 1100 },
        ],
      },
    ])

    expect(indexed[0]?.[1]?.date).toBe('2026-02-01')
    expect(indexed[0]?.[1]?.raw).toBe(1100)
    expect(indexed[0]?.[1]?.value).toBeCloseTo(110)
  })

  it('finds the point nearest the pointer', () => {
    const points = [
      { date: '2026-01-01', value: 1 },
      { date: '2026-01-11', value: 2 },
    ]

    expect(nearestPointIndex(points, 0.05, '2026-01-01', '2026-01-11')).toBe(0)
    expect(nearestPointIndex(points, 0.95, '2026-01-01', '2026-01-11')).toBe(1)
  })

  it('falls back to the nearest day when the date has no point', () => {
    const points = [
      { date: '2026-01-01', value: 1 },
      { date: '2026-01-05', value: 2 },
    ]

    expect(pointOn(points, '2026-01-02')).toEqual(points[0])
    expect(pointOn(points, '2026-01-05')).toEqual(points[1])
  })
})
