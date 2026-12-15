//! One evaluation of a portfolio's enabled rules: read the report and the latest
//! prices, decide which rules are breached, and store an alert for each until its
//! cooldown holds.

use std::collections::{BTreeMap, BTreeSet};

use jiff::{SignedDuration, civil::Date};
use rust_decimal::Decimal;
use saffron_core::{freshness, performance};
use saffron_db::{
    alerts::{self, Alert, NewAlert, Rule},
    decimal, instruments,
    portfolios::Portfolio,
    prices, time, transactions,
};

use super::formula::FormulaPass;
use crate::{
    alerts::{COOLDOWN_HOURS, RuleKind},
    error::ApiResult,
    performance::report_of,
    state::AppState,
};

/// How far back the drawdown looks.
pub const DRAWDOWN_DAYS: i64 = 365;

/// A rule that fired, ready to be stored.
pub(super) struct Candidate {
    kind: RuleKind,
    alert: NewAlert,
}

impl Candidate {
    /// The same alert raised at `grade` against `threshold`, for a source whose
    /// reading picks its grade and line.
    pub(super) fn graded(mut self, grade: String, threshold: Option<String>) -> Self {
        self.alert.grade = grade;
        self.alert.threshold = threshold;
        self
    }
}

/// Evaluates every enabled rule of `portfolio` and returns the alerts it stored, in
/// rule order.
pub async fn portfolio(state: &AppState, portfolio: &Portfolio) -> ApiResult<Vec<Alert>> {
    let rules = alerts::enabled_rules(&state.pool, portfolio.id).await?;
    if rules.is_empty() {
        return Ok(Vec::new());
    }
    let now = state.clock.now();
    let today = now.to_zoned_datetime(state.timezone.clone()).date();
    let from = today
        .checked_sub(jiff::Span::new().days(DRAWDOWN_DAYS))
        .unwrap_or(today);
    let report = if rules.iter().any(needs_report) {
        let stored = transactions::list(&state.pool, portfolio.id).await?;
        Some(report_of(state, portfolio, stored, from, today).await?.0)
    } else {
        None
    };
    // Formula rules read their own context; it is built once for the whole pass.
    let formula_pass = if rules.iter().any(is_formula) {
        Some(FormulaPass::build(state, portfolio).await?)
    } else {
        None
    };
    let mut candidates = Vec::new();
    let mut seen_levels = Vec::new();
    for rule in &rules {
        let Some(kind) = RuleKind::parse(&rule.kind) else {
            tracing::warn!(rule = rule.id, kind = %rule.kind, "unknown alert rule kind");
            continue;
        };
        let fired = match kind {
            RuleKind::PriceAbove | RuleKind::PriceBelow => {
                price(state, rule, kind).await?.into_iter().collect()
            }
            RuleKind::DailyMove => daily_move(report.as_ref(), rule).into_iter().collect(),
            RuleKind::Drawdown => drawdown(report.as_ref(), rule).into_iter().collect(),
            RuleKind::Drift => drift(report.as_ref(), rule),
            RuleKind::Concentration => concentration(report.as_ref(), rule),
            RuleKind::StalePrice => stale(state, report.as_ref(), rule).await?,
            RuleKind::MarketFall => super::market::fall(state, portfolio, rule, today)
                .await?
                .into_iter()
                .collect(),
            RuleKind::MarketVix => super::market::vix(state, rule, today)
                .await?
                .into_iter()
                .collect(),
            // The news impact run raises news-impact rules, and a stored outlook
            // raises its own.
            RuleKind::NewsImpact | RuleKind::OutlookFall => Vec::new(),
            RuleKind::RiskLevel => {
                let (fired, seen) = super::risk_level::entered(state, portfolio, rule).await?;
                seen_levels.push(seen);
                fired
            }
            RuleKind::Formula => formula_pass
                .as_ref()
                .map_or_else(Vec::new, |pass| pass.candidates(rule)),
        };
        candidates.extend(fired);
    }
    let stored = store(state, candidates, now).await?;
    // Only once the alerts are stored is a level known to have been reported.
    super::risk_level::remember(state, &seen_levels).await?;
    Ok(stored)
}

/// Whether `rule` watches a formula.
fn is_formula(rule: &Rule) -> bool {
    rule.kind == RuleKind::Formula.as_str()
}

/// Whether a rule reads the performance report.
fn needs_report(rule: &Rule) -> bool {
    RuleKind::parse(&rule.kind).is_some_and(|kind| {
        !matches!(
            kind,
            RuleKind::PriceAbove
                | RuleKind::PriceBelow
                | RuleKind::NewsImpact
                | RuleKind::MarketFall
                | RuleKind::MarketVix
                | RuleKind::Formula
                | RuleKind::RiskLevel
                | RuleKind::OutlookFall
        )
    })
}

async fn price(state: &AppState, rule: &Rule, kind: RuleKind) -> ApiResult<Option<Candidate>> {
    let Some(instrument_id) = rule.instrument_id else {
        return Ok(None);
    };
    let Some(limit) = threshold(rule) else {
        return Ok(None);
    };
    let Some(price) = prices::latest(&state.pool, instrument_id).await? else {
        return Ok(None);
    };
    let hit = match kind {
        RuleKind::PriceAbove => price.close > limit,
        RuleKind::PriceBelow => price.close < limit,
        _ => false,
    };
    Ok(hit.then(|| fired(rule, kind, Some(instrument_id), None, price.close)))
}

/// A holding's day move across the accounts that hold it, in percent.
///
/// The start value is rebuilt from each row's own change and percent, because the
/// end value counts units bought today while the change does not: a row that gained
/// units today must not dilute the move.
fn daily_move(report: Option<&performance::Report>, rule: &Rule) -> Option<Candidate> {
    let report = report?;
    let instrument_id = rule.instrument_id?;
    let limit = threshold(rule)?;
    let mut start = Decimal::ZERO;
    let mut change = Decimal::ZERO;
    for holding in report
        .holdings
        .iter()
        .filter(|holding| holding.instrument_id == instrument_id)
    {
        // A row with no percent held no units through the day, so it has no move.
        let (Some(day), Some(percent)) = (holding.day_change_value, holding.day_change_percent)
        else {
            continue;
        };
        change += day;
        start += if percent.is_zero() {
            // Nothing moved, so the end value is the start value less what it gained.
            holding.value - day
        } else {
            day / percent * Decimal::from(100)
        };
    }
    if start <= Decimal::ZERO {
        return None;
    }
    let percent = change / start * Decimal::from(100);
    (percent.abs() >= limit).then(|| {
        fired(
            rule,
            RuleKind::DailyMove,
            Some(instrument_id),
            None,
            percent,
        )
    })
}

/// The fall from the peak of the flow-adjusted value series over the last year.
fn drawdown(report: Option<&performance::Report>, rule: &Rule) -> Option<Candidate> {
    let limit = threshold(rule)?;
    let drop = drawdown_percent(&report?.points);
    (drop >= limit).then(|| fired(rule, RuleKind::Drawdown, None, None, drop))
}

/// The drop of the index's last point from its peak, in percent.
fn drawdown_percent(points: &[performance::Point]) -> Decimal {
    let mut index = Decimal::ONE;
    let mut peak = Decimal::ONE;
    let mut previous: Option<Decimal> = None;
    for point in points {
        if let Some(before) = previous {
            // A flow leaves the day at its close, so the day's growth is what the
            // value kept after the flow brought in, against the day before.
            let after = point.value - point.flow;
            if before > Decimal::ZERO && after > Decimal::ZERO {
                index *= after / before;
                peak = peak.max(index);
            }
        }
        previous = Some(point.value);
    }
    (peak - index) / peak * Decimal::from(100)
}

/// Every asset class whose share is at least the threshold from its target.
fn drift(report: Option<&performance::Report>, rule: &Rule) -> Vec<Candidate> {
    let Some(report) = report else {
        return Vec::new();
    };
    let Some(limit) = threshold(rule) else {
        return Vec::new();
    };
    report
        .allocation
        .asset_class
        .iter()
        .filter_map(|share| {
            let drift = share.drift_pp?;
            (drift.abs() >= limit)
                .then(|| fired(rule, RuleKind::Drift, None, Some(share.key.clone()), drift))
        })
        .collect()
}

/// Every holding whose weight is at least the threshold.
fn concentration(report: Option<&performance::Report>, rule: &Rule) -> Vec<Candidate> {
    let Some(report) = report else {
        return Vec::new();
    };
    let Some(limit) = threshold(rule) else {
        return Vec::new();
    };
    let mut weights: BTreeMap<i64, Decimal> = BTreeMap::new();
    for holding in &report.holdings {
        *weights.entry(holding.instrument_id).or_default() += holding.weight_percent;
    }
    weights
        .into_iter()
        .filter(|(_, weight)| *weight >= limit)
        .map(|(instrument_id, weight)| {
            fired(
                rule,
                RuleKind::Concentration,
                Some(instrument_id),
                None,
                weight,
            )
        })
        .collect()
}

/// Every held instrument whose latest price is stale, keyed by that price's date so
/// the same stale price alerts once.
async fn stale(
    state: &AppState,
    report: Option<&performance::Report>,
    rule: &Rule,
) -> ApiResult<Vec<Candidate>> {
    let Some(report) = report else {
        return Ok(Vec::new());
    };
    let ids: BTreeSet<i64> = report
        .holdings
        .iter()
        .filter(|holding| holding.quantity > Decimal::ZERO)
        .map(|holding| holding.instrument_id)
        .collect();
    let mut out = Vec::new();
    for id in ids {
        let Some(instrument) = instruments::get(&state.pool, id).await? else {
            continue;
        };
        let Some(view) = crate::prices::latest_view(state, &instrument).await? else {
            continue;
        };
        if !view.stale {
            continue;
        }
        let Ok(price_date) = view.date.parse::<Date>() else {
            tracing::warn!(instrument = id, date = %view.date, "stored price date is unreadable");
            continue;
        };
        // The staleness flag was judged in the instrument's trading zone, so the
        // age it reports is counted there too.
        let timezone = crate::prices::trading_timezone(state, &instrument);
        let today = state.clock.now().to_zoned_datetime(timezone).date();
        let age = freshness::business_days_after(price_date, today);
        out.push(fired(
            rule,
            RuleKind::StalePrice,
            Some(id),
            Some(view.date),
            Decimal::from(age),
        ));
    }
    Ok(out)
}

/// A candidate alert for `rule`.
pub(super) fn fired(
    rule: &Rule,
    kind: RuleKind,
    instrument_id: Option<i64>,
    detail: Option<String>,
    value: Decimal,
) -> Candidate {
    Candidate {
        kind,
        alert: NewAlert {
            rule_id: rule.id,
            portfolio_id: rule.portfolio_id,
            instrument_id,
            detail,
            value: decimal::to_text(value),
            threshold: rule.threshold.clone(),
            grade: rule.grade.clone(),
        },
    }
}

/// The rule's threshold, or `None` when it is missing or unreadable.
pub(super) fn threshold(rule: &Rule) -> Option<Decimal> {
    if !RuleKind::parse(&rule.kind).is_some_and(RuleKind::has_threshold) {
        return None;
    }
    if let Some(Ok(value)) = rule.threshold.as_deref().map(decimal::from_text) {
        return Some(value);
    }
    tracing::warn!(
        rule = rule.id,
        threshold = ?rule.threshold,
        "alert rule has no readable threshold"
    );
    None
}

/// Stores each candidate whose cooldown has passed, in rule order.
///
/// The pass lock is held here, not across the evaluation: two passes may build the
/// same report, but only one can look at the cooldown and insert.
pub(super) async fn store(
    state: &AppState,
    candidates: Vec<Candidate>,
    now: jiff::Timestamp,
) -> ApiResult<Vec<Alert>> {
    let fired_at = time::to_text(now);
    let since = time::to_text(now - SignedDuration::from_hours(COOLDOWN_HOURS));
    let mut stored = Vec::new();
    {
        let _pass = state.alert_runs.lock().await;
        for candidate in candidates {
            let alert = candidate.alert;
            let Some(id) = alerts::record(&state.pool, &alert, &fired_at, &since).await? else {
                continue;
            };
            stored.push((id, candidate.kind, alert));
        }
    }
    // The names are read after the lock is released: they do not need it, and a
    // read has no place under it.
    let mut saved = Vec::with_capacity(stored.len());
    for (id, kind, alert) in stored {
        let instrument = match alert.instrument_id {
            Some(id) => instruments::get(&state.pool, id).await?,
            None => None,
        };
        saved.push(Alert {
            id,
            rule_id: alert.rule_id,
            kind: kind.as_str().to_owned(),
            portfolio_id: alert.portfolio_id,
            instrument_id: alert.instrument_id,
            detail: alert.detail.clone(),
            instrument_name: instrument
                .as_ref()
                .map(|instrument| instrument.name.clone()),
            instrument_currency: instrument.map(|instrument| instrument.currency),
            value: alert.value.clone(),
            threshold: alert.threshold.clone(),
            fired_at: fired_at.clone(),
            read_at: None,
            grade: alert.grade.clone(),
        });
    }
    Ok(saved)
}
