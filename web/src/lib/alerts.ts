/** Alert rules and the alerts they fired, as the API shows them. */

import type { TFunction } from 'i18next'
import { formatDate, formatDateTime, formatPercent, formatPoints, formatShare } from './format'

export type RuleKind =
  | 'price_above'
  | 'price_below'
  | 'daily_move'
  | 'drawdown'
  | 'drift'
  | 'concentration'
  | 'stale_price'
  | 'news_impact'
  | 'market_fall'
  | 'market_vix'
  | 'formula'
  | 'risk_level'
  | 'outlook_fall'

/** How far an alert travels: the inbox, also the digest, also the phone. */
export type Grade = 'info' | 'watch' | 'act'

/** Every grade, weakest first. */
export const GRADES: readonly Grade[] = ['info', 'watch', 'act']

export interface RuleView {
  id: number
  kind: RuleKind
  instrument_id: number | null
  threshold: string | null
  enabled: boolean
  grade: Grade
  /** The grade of weaker readings, for the kinds that grade two ways. */
  lower_grade: Grade | null
  created_at: string
  updated_at: string
}

/** Whether a rule of `kind` grades its weaker readings apart. */
export function hasLowerGrade(kind: RuleKind): boolean {
  return kind === 'news_impact' || kind === 'risk_level'
}

export interface AlertView {
  id: number
  rule_id: number
  kind: RuleKind
  portfolio_id: number
  instrument_id: number | null
  detail: string | null
  instrument_name: string | null
  instrument_currency: string | null
  value: string
  threshold: string | null
  fired_at: string
  read_at: string | null
  grade: Grade
}

/** The kinds a rule on one instrument can watch. */
export const INSTRUMENT_KINDS: readonly RuleKind[] = ['price_above', 'price_below', 'daily_move']

/** The kinds a rule on the whole portfolio can watch. */
export const PORTFOLIO_KINDS: readonly RuleKind[] = [
  'drawdown',
  'drift',
  'concentration',
  'stale_price',
  'news_impact',
  'market_fall',
  'market_vix',
  'risk_level',
  'outlook_fall',
]

/** Whether the kind compares against a number. */
export function needsThreshold(kind: RuleKind): boolean {
  return kind !== 'stale_price' && kind !== 'formula' && kind !== 'risk_level'
}

/** The translation key naming a kind. */
export function kindLabel(kind: RuleKind): string {
  return `alerts.kind.${kind}`
}

/** The translation key hinting at what a kind compares. */
export function kindHint(kind: RuleKind): string {
  return `alerts.kindHint.${kind}`
}

/** A decimal as a number, without a sign. */
function formatDecimal(text: string): string {
  const value = Number(text)
  if (!Number.isFinite(value)) return text
  return new Intl.NumberFormat(undefined, { maximumFractionDigits: 2 }).format(value)
}

/** A price with its currency when known. */
function formatPrice(text: string | null, currency: string | null): string {
  if (text === null) return '—'
  const number = formatDecimal(text)
  return currency === null ? number : `${number} ${currency}`
}

/** The threshold as a rule shows it, with its unit. */
export function thresholdText(rule: RuleView, currency: string | null, t: TFunction): string {
  if (!needsThreshold(rule.kind) || rule.threshold === null) return t('alerts.noThreshold')
  switch (rule.kind) {
    case 'price_above':
    case 'price_below':
      return formatPrice(rule.threshold, currency)
    case 'daily_move':
    case 'drawdown':
    case 'concentration':
    case 'market_fall':
    case 'outlook_fall':
      return formatShare(rule.threshold)
    case 'drift':
      return formatPoints(rule.threshold)
    case 'news_impact':
      return t('alerts.impactThreshold', { value: formatDecimal(rule.threshold) })
    case 'market_vix':
      return formatDecimal(rule.threshold)
    default:
      return rule.threshold
  }
}

/** One line saying what an alert found, in the interface's own words. */
export function alertLine(alert: AlertView, t: TFunction): string {
  const name = alert.instrument_name ?? alert.detail ?? t('alerts.thePortfolio')
  switch (alert.kind) {
    case 'price_above':
      return t('alerts.line.price_above', {
        name,
        value: formatPrice(alert.value, alert.instrument_currency),
        threshold: formatPrice(alert.threshold, alert.instrument_currency),
      })
    case 'price_below':
      return t('alerts.line.price_below', {
        name,
        value: formatPrice(alert.value, alert.instrument_currency),
        threshold: formatPrice(alert.threshold, alert.instrument_currency),
      })
    case 'daily_move':
      return t('alerts.line.daily_move', { name, value: formatPercent(alert.value) })
    case 'drawdown':
      return t('alerts.line.drawdown', { value: formatShare(alert.value) })
    case 'drift': {
      const className =
        alert.detail === null
          ? t('alerts.thePortfolio')
          : t(`assetClass.${alert.detail}`, { defaultValue: alert.detail })
      return t('alerts.line.drift', { name: className, value: formatPoints(alert.value) })
    }
    case 'concentration':
      return t('alerts.line.concentration', { name, value: formatShare(alert.value) })
    case 'stale_price':
      return t('alerts.line.stale_price', {
        name,
        date: alert.detail === null ? '' : formatDate(alert.detail),
        days: formatDecimal(alert.value),
      })
    case 'news_impact':
      return t('alerts.line.news_impact', {
        name,
        value: formatDecimal(alert.value),
      })
    case 'market_fall':
      return t('alerts.line.market_fall', { name, value: formatShare(alert.value) })
    case 'market_vix':
      return t('alerts.line.market_vix', { value: formatDecimal(alert.value) })
    case 'risk_level': {
      // The detail is `figure:level`, as the server writes it.
      const [figure = '', level = ''] = (alert.detail ?? '').split(':')
      return t('alerts.line.risk_level', {
        figure: t(`risk.figure.${figure}`, { defaultValue: figure }),
        level: t(`risk.level.${level}`, { defaultValue: level }).toLowerCase(),
        value: formatDecimal(alert.value),
      })
    }
    case 'outlook_fall':
      return t('alerts.line.outlook_fall', { name, value: formatShare(alert.value) })
    case 'formula':
      return alert.instrument_name === null
        ? t('alerts.line.formula', { formula: alert.detail ?? '' })
        : t('alerts.line.formula_holding', {
            name: alert.instrument_name,
            formula: alert.detail ?? '',
          })
  }
}

/** When an alert fired, in the interface's own words. */
export function firedAt(alert: AlertView): string {
  return formatDateTime(alert.fired_at)
}
