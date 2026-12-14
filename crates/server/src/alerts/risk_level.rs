//! The risk-level source: an alert when one of the portfolio's risk figures
//! enters amber or red.
//!
//! The rule remembers the level it last saw each figure at, so a figure that
//! stays red alerts once, and one that recovers and turns again alerts again.
//! Red takes the rule's grade and amber its lower grade.

use std::collections::BTreeMap;

use saffron_db::{alerts, alerts::Rule, decimal, portfolios::Portfolio};

use super::{
    RuleKind,
    evaluate::{Candidate, fired},
};
use crate::{error::ApiResult, risk, state::AppState};

/// How bad a level is: green below amber below red; an unknown word reads as
/// green.
fn rank(level: &str) -> u8 {
    match level {
        "red" => 2,
        "amber" => 1,
        _ => 0,
    }
}

/// The levels one rule saw in a pass, saved by [`remember`] once the pass has
/// stored its alerts.
pub(super) struct Seen {
    rule_id: i64,
    levels: Vec<(String, String)>,
}

/// The figures that entered a worse level since the rule last looked, as
/// alerts, and the levels it sees now. The levels are not saved here: a pass
/// that fails before its alerts are stored must see the same entries again.
pub(super) async fn entered(
    state: &AppState,
    portfolio: &Portfolio,
    rule: &Rule,
) -> ApiResult<(Vec<Candidate>, Seen)> {
    let view = risk::view(state, portfolio).await?;
    let before: BTreeMap<String, String> = alerts::risk_levels(&state.pool, rule.id)
        .await?
        .into_iter()
        .collect();
    let mut out = Vec::new();
    for figure in &view.figures {
        let was = before.get(&figure.key).map_or(0, |level| rank(level));
        let now = rank(&figure.level);
        if now <= was {
            continue;
        }
        let Some(value) = figure
            .value
            .as_deref()
            .and_then(|text| decimal::from_text(text).ok())
        else {
            continue;
        };
        let (line, grade) = if now == rank("red") {
            (&figure.red, rule.grade.clone())
        } else {
            (
                &figure.amber,
                rule.lower_grade
                    .clone()
                    .unwrap_or_else(|| rule.grade.clone()),
            )
        };
        let candidate = fired(
            rule,
            RuleKind::RiskLevel,
            None,
            Some(format!("{}:{}", figure.key, figure.level)),
            value,
        );
        out.push(candidate.graded(grade, Some(line.clone())));
    }
    let levels = view
        .figures
        .into_iter()
        .map(|figure| (figure.key, figure.level))
        .collect();
    Ok((
        out,
        Seen {
            rule_id: rule.id,
            levels,
        },
    ))
}

/// Saves the levels each rule saw, for the next pass to compare against.
pub(super) async fn remember(state: &AppState, seen: &[Seen]) -> ApiResult<()> {
    for rule in seen {
        let levels: Vec<(&str, &str)> = rule
            .levels
            .iter()
            .map(|(figure, level)| (figure.as_str(), level.as_str()))
            .collect();
        alerts::store_risk_levels(&state.pool, rule.rule_id, &levels).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::rank;

    #[test]
    fn red_is_worse_than_amber_is_worse_than_green() {
        assert!(rank("red") > rank("amber"));
        assert!(rank("amber") > rank("green"));
        assert_eq!(rank("unknown"), rank("green"));
    }
}
