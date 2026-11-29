import { describe, expect, it } from 'vitest'
import { i18n } from '@/i18n'
import { formatPoints } from './format'
import { alertLine, type AlertView } from './alerts'

const DRIFT: AlertView = {
  id: 7,
  rule_id: 10,
  kind: 'drift',
  portfolio_id: 7,
  instrument_id: null,
  detail: 'real_estate',
  instrument_name: null,
  instrument_currency: null,
  value: '3',
  threshold: '2',
  fired_at: '2026-11-29T10:30:00Z',
  read_at: null,
}

describe('alertLine', () => {
  it('names a drifting class in the interface words', () => {
    const t = i18n.getFixedT('en')

    expect(alertLine(DRIFT, t)).toBe(`Real estate is ${formatPoints('3')} from its target`)
  })
})
