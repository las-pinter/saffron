//! The alert a reading raises, mapped to the shape the inbox and the push use.

use rust_decimal::Decimal;
use saffron_db::{
    alerts::{Alert, NewAlert, Rule},
    decimal,
    portfolios::Portfolio,
};

use crate::alerts::RuleKind;

/// The alert `impact` raises, when it meets a rule's threshold.
pub(super) fn alert_for(
    rules: &[Rule],
    portfolio: &Portfolio,
    title: &str,
    impact: i64,
) -> Option<NewAlert> {
    let impact = Decimal::from(impact);
    let rule = rules
        .iter()
        .find(|rule| threshold(rule).is_some_and(|limit| impact >= limit))?;
    // Only news about held instruments is read, so the impact alone picks the
    // grade: the top impact takes the rule's grade, a lesser one its lower grade.
    let grade = if impact >= Decimal::from(TOP_IMPACT) {
        rule.grade.clone()
    } else {
        rule.lower_grade
            .clone()
            .unwrap_or_else(|| rule.grade.clone())
    };
    Some(NewAlert {
        rule_id: rule.id,
        portfolio_id: portfolio.id,
        instrument_id: None,
        detail: Some(title.to_owned()),
        value: decimal::to_text(impact),
        threshold: rule.threshold.clone(),
        grade,
    })
}

/// The highest impact a reading gives, the one a rule's upper grade is for.
const TOP_IMPACT: i64 = 5;

/// The alert as the API shows it, once its row is stored.
pub(super) fn stored_alert(id: i64, alert: NewAlert, fired_at: String) -> Alert {
    Alert {
        id,
        rule_id: alert.rule_id,
        kind: RuleKind::NewsImpact.as_str().to_owned(),
        portfolio_id: alert.portfolio_id,
        instrument_id: alert.instrument_id,
        detail: alert.detail,
        instrument_name: None,
        instrument_currency: None,
        value: alert.value,
        threshold: alert.threshold,
        fired_at,
        read_at: None,
        grade: alert.grade,
    }
}

/// The rule's minimum impact, or `None` when it is missing or unreadable.
fn threshold(rule: &Rule) -> Option<Decimal> {
    if let Some(Ok(value)) = rule.threshold.as_deref().map(decimal::from_text) {
        return Some(value);
    }
    tracing::warn!(
        rule = rule.id,
        "a news-impact rule has no readable threshold"
    );
    None
}
