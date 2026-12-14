import { describe, expect, it } from 'vitest'
import { i18n } from '@/i18n'
import { formatDate, formatPoints } from './format'
import { alertLine, needsThreshold, thresholdText, type AlertView, type RuleView } from './alerts'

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
  grade: 'info',
}

describe('alertLine', () => {
  it('names a drifting class in the interface words', () => {
    const t = i18n.getFixedT('en')

    expect(alertLine(DRIFT, t)).toBe(`Real estate is ${formatPoints('3')} from its target`)
  })

  it('names a concentration with its weight, not a share of the book', () => {
    const t = i18n.getFixedT('en')

    expect(
      alertLine(
        {
          ...DRIFT,
          kind: 'concentration',
          instrument_id: 3,
          instrument_name: 'Nokia',
          value: '12.5',
        },
        t,
      ),
    ).toBe('Nokia has a weight of 12.5%')
  })

  it('shows a high-impact story with its impact', () => {
    const t = i18n.getFixedT('en')

    expect(
      alertLine({ ...DRIFT, kind: 'news_impact', detail: 'Nokia wins an order', value: '5' }, t),
    ).toBe('Nokia wins an order — impact 5/5')
  })

  it('names the risk figure that turned and its level', () => {
    const t = i18n.getFixedT('en')

    expect(
      alertLine({ ...DRIFT, kind: 'risk_level', detail: 'largest_holding:red', value: '42.5' }, t),
    ).toBe('Largest holding turned red at 42.5')
  })

  it('names the instrument a falling outlook is about', () => {
    const t = i18n.getFixedT('en')

    expect(
      alertLine(
        {
          ...DRIFT,
          kind: 'outlook_fall',
          detail: null,
          instrument_id: 3,
          instrument_name: 'Nokia',
          value: '62',
        },
        t,
      ),
    ).toBe('The outlook for Nokia gives a 62% chance of a 20% fall within a year')
  })

  it('names the formula a portfolio alert matched', () => {
    const t = i18n.getFixedT('en')

    expect(alertLine({ ...DRIFT, kind: 'formula', detail: 'Drift watch', value: '1' }, t)).toBe(
      'The formula Drift watch matched',
    )
  })

  it('names the holding and the formula a holding alert matched', () => {
    const t = i18n.getFixedT('en')

    expect(
      alertLine(
        {
          ...DRIFT,
          kind: 'formula',
          detail: 'Watch drift',
          instrument_id: 3,
          instrument_name: 'Nokia',
          value: '1',
        },
        t,
      ),
    ).toBe('Nokia matched the formula Watch drift')
  })

  it('shows a stale price with its day in the interface words', () => {
    const t = i18n.getFixedT('en')

    expect(
      alertLine(
        {
          ...DRIFT,
          kind: 'stale_price',
          instrument_id: 3,
          instrument_name: 'Nokia',
          detail: '2026-11-27',
          value: '3',
          threshold: null,
        },
        t,
      ),
    ).toBe(`The price of Nokia (${formatDate('2026-11-27')}) is 3 business days old`)
  })
})

describe('thresholdText', () => {
  const rule: RuleView = {
    id: 1,
    kind: 'news_impact',
    instrument_id: null,
    threshold: '4',
    enabled: true,
    grade: 'act',
    lower_grade: 'watch',
    created_at: '2026-11-29T09:00:00Z',
    updated_at: '2026-11-29T09:00:00Z',
  }

  it('names the minimum impact of a news rule', () => {
    const t = i18n.getFixedT('en')

    expect(thresholdText(rule, null, t)).toBe('impact at least 4')
  })
})

describe('needsThreshold', () => {
  it('keeps a formula rule from showing a threshold', () => {
    expect(needsThreshold('formula')).toBe(false)
  })
})
