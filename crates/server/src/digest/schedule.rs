//! The daily digest run: once a local day at 07:00, for every active portfolio.

use std::time::Duration;

use saffron_db::{audit, portfolios, settings};
use serde_json::json;

use crate::{state::AppState, users::record_audit};

use super::{Run, enabled, run_portfolio, skip_key};

/// The local hour after which the digest runs.
const HOUR: i8 = 7;
/// The local day the digest last ran.
const RAN_ON: &str = "digest.ran_on";
/// How often the job checks the clock.
const TICK: Duration = Duration::from_secs(60);

/// Runs the digest for every active portfolio, once per local day after
/// [`HOUR`]; a provider failure stops the pass so a spent budget is not retried
/// portfolio after portfolio.
pub async fn tick(state: &AppState) -> crate::error::ApiResult<()> {
    let now = state.clock.now();
    let local = now.to_zoned_datetime(state.timezone.clone());
    if local.hour() < HOUR || !enabled(state).await? {
        return Ok(());
    }
    let day = local.date().to_string();
    if settings::get(&state.pool, RAN_ON).await?.as_deref() == Some(day.as_str()) {
        return Ok(());
    }
    let mut written = 0_u64;
    let mut stopped: Option<String> = None;
    for id in portfolios::active_ids(&state.pool).await? {
        let Some(portfolio) = portfolios::get(&state.pool, id).await? else {
            continue;
        };
        // A stored day is skipped inside the run's own lock, so a retry after a
        // failure never rewrites a brief or pushes twice.
        match run_portfolio(state, &portfolio, Run::Daily).await {
            Ok(Some(_)) => written += 1,
            Ok(None) => {}
            Err(error) => {
                let code = error.code().to_owned();
                tracing::warn!(%error, portfolio = id, "the daily digest failed");
                // A blank, truncated, or reasoning-only brief is this
                // portfolio's bad luck, not a reason to deny the others their
                // brief; its own day mark keeps it from being paid for again.
                if matches!(
                    code.as_str(),
                    "ai_blank_brief" | "ai_reply_truncated" | "ai_reasoning_only"
                ) {
                    settings::set(&state.pool, &skip_key(id), &day).await?;
                    continue;
                }
                stopped = Some(code);
                break;
            }
        }
    }
    // A transient failure is tried again on the next tick; a permanent one (no
    // provider, no budget, a refusal) marks the day so it is not retried, and
    // paid again, every minute.
    let permanent = stopped.as_deref().is_some_and(|code| {
        matches!(
            code,
            "ai_not_configured" | "ai_cap_reached" | "ai_rate_limited" | "ai_refused"
        )
    });
    if stopped.is_none() || permanent {
        settings::set(&state.pool, RAN_ON, &day).await?;
    }
    if written > 0 {
        let detail = json!({ "digests": written }).to_string();
        record_audit(
            state,
            audit::Entry {
                user_id: None,
                action: "digest.run",
                target: None,
                detail: Some(&detail),
            },
        )
        .await;
    }
    Ok(())
}

/// Starts the digest job; its first check runs as soon as the job starts.
pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut every = tokio::time::interval(TICK);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            if let Err(error) = tick(&state).await {
                tracing::warn!(%error, "the digest job failed");
            }
        }
    });
}
