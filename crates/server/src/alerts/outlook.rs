//! The outlook-fall source: an alert when a stored outlook gives a 1-year
//! chance of a 20% fall above the rule's threshold.
//!
//! Outlooks are asked for on demand, so this source is raised by the outlook
//! request itself, not by the daily pass. Only the 1-year horizon is read: the
//! longer horizons carry higher odds by their length alone.

use rust_decimal::{Decimal, prelude::FromPrimitive};
use saffron_db::{alerts, outlooks, portfolios::Portfolio};

use super::{
    RuleKind,
    evaluate::{fired, store, threshold},
};
use crate::{error::ApiResult, state::AppState};

/// The horizon the source reads, in years.
pub const HORIZON_YEARS: i64 = 1;

/// Raises the outlook-fall alert a just-stored `outlook` calls for. The outlook
/// is stored either way, so a failure is logged, not returned.
pub async fn raise_for(state: &AppState, portfolio: &Portfolio, outlook: &outlooks::Outlook) {
    let Some(horizon) = outlook
        .horizons
        .iter()
        .find(|horizon| horizon.years == HORIZON_YEARS)
    else {
        return;
    };
    if let Err(error) = raise(state, portfolio, outlook.instrument_id, horizon.falls_20).await {
        tracing::warn!(%error, "cannot raise the outlook-fall alert");
    }
}

/// Raises the portfolio's outlook-fall alert for `instrument_id` when its
/// 1-year chance of a 20% fall, a fraction, is above the rule's threshold in
/// percent, and pushes it when its grade says so. A portfolio without an
/// enabled rule raises nothing.
pub async fn raise(
    state: &AppState,
    portfolio: &Portfolio,
    instrument_id: i64,
    falls_20: f64,
) -> ApiResult<()> {
    let rules = alerts::enabled_rules(&state.pool, portfolio.id).await?;
    let Some(rule) = rules
        .iter()
        .find(|rule| rule.kind == RuleKind::OutlookFall.as_str())
    else {
        return Ok(());
    };
    let Some(limit) = threshold(rule) else {
        return Ok(());
    };
    let Some(percent) = Decimal::from_f64(falls_20 * 100.0).map(|value| value.round_dp(1)) else {
        return Ok(());
    };
    if percent <= limit {
        return Ok(());
    }
    let candidate = fired(
        rule,
        RuleKind::OutlookFall,
        Some(instrument_id),
        None,
        percent,
    );
    let stored = store(state, vec![candidate], state.clock.now()).await?;
    crate::notify::deliver(state, &portfolio.name, &stored).await;
    Ok(())
}
