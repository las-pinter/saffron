//! The weekly review run: once a week, on Sunday after 22:30 in the
//! installation zone, after the 22:00 alert pass, for every active portfolio.

use std::time::Duration;

use jiff::civil::Weekday;
use saffron_db::{audit, portfolios, settings};
use serde_json::json;

use crate::{state::AppState, users::record_audit};

use super::{enabled, run::run_portfolio};

/// The local hour and minute after which Sunday's review runs.
const AT: (i8, i8) = (22, 30);
/// The Sunday the review last ran for every portfolio.
const RAN_ON: &str = "review.ran_on";
/// How often the job checks the clock.
const TICK: Duration = Duration::from_secs(60);

/// Writes the week's review for every active portfolio once, on Sunday after
/// [`AT`]. A portfolio whose review fails is tried again on the next tick; the
/// stored ones are not written twice.
pub async fn tick(state: &AppState) -> crate::error::ApiResult<()> {
    let local = state.clock.now().to_zoned_datetime(state.timezone.clone());
    if local.weekday() != Weekday::Sunday
        || (local.hour(), local.minute()) < AT
        || !enabled(state).await?
    {
        return Ok(());
    }
    let week = local.date().to_string();
    if settings::get(&state.pool, RAN_ON).await?.as_deref() == Some(week.as_str()) {
        return Ok(());
    }
    let mut written = 0_u64;
    let mut failed = false;
    for id in portfolios::active_ids(&state.pool).await? {
        let Some(portfolio) = portfolios::get(&state.pool, id).await? else {
            continue;
        };
        match run_portfolio(state, &portfolio, &week).await {
            Ok(Some(_)) => written += 1,
            Ok(None) => {}
            Err(error) => {
                // One portfolio's failure does not hold back the others.
                tracing::warn!(%error, portfolio = id, "the weekly review failed");
                failed = true;
            }
        }
    }
    if !failed {
        settings::set(&state.pool, RAN_ON, &week).await?;
    }
    if written > 0 {
        let detail = json!({ "reviews": written, "week": week }).to_string();
        record_audit(
            state,
            audit::Entry {
                user_id: None,
                action: "review.run",
                target: None,
                detail: Some(&detail),
            },
        )
        .await;
    }
    Ok(())
}

/// Starts the weekly review job; its first check runs as soon as the job starts.
pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut every = tokio::time::interval(TICK);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            if let Err(error) = tick(&state).await {
                tracing::warn!(%error, "the weekly review job failed");
            }
        }
    });
}
