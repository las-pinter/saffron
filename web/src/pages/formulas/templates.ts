/**
 * The ready-made sell rules the formula editor offers on a holding.
 *
 * A template only fills the editor: the save is an ordinary formula, so the
 * owner can change its line or turn it off like any other. Saffron warns and
 * never sells.
 */
export interface SellRuleTemplate {
  /** The key its name and description carry in the translation file. */
  key: 'fallFromPeak' | 'weightCap' | 'brokenReason'
  /** The expression the editor fills in. */
  expression: string
}

export const SELL_RULE_TEMPLATES: SellRuleTemplate[] = [
  { key: 'fallFromPeak', expression: 'holding.fall_from_peak_percent >= 20' },
  { key: 'weightCap', expression: 'holding.weight_percent > 10' },
  { key: 'brokenReason', expression: 'holding.reason_broken' },
]
