//! The daily scan job: at 08:00 in the installation zone, the scan metrics for
//! every instrument the universe and the watchlists cover, then the opt-in AI
//! review for each active portfolio.

use std::time::Duration;

use saffron_db::{portfolios, settings};

use crate::state::AppState;

use super::{enabled, review, scan};

/// The local hour after which the scan runs.
const HOUR: i8 = 8;
/// The local day the scan last ran.
pub const SCANNED_ON: &str = "discovery.scanned_on";
/// How often the job checks the clock.
const TICK: Duration = Duration::from_secs(60);

/// Runs the scan once per local day after [`HOUR`], then the AI review of each
/// active portfolio when [`enabled`]. The day is marked after the scan, so a
/// review failure does not make the whole pass repeat every minute.
pub async fn tick(state: &AppState) -> crate::error::ApiResult<()> {
    let local = state.clock.now().to_zoned_datetime(state.timezone.clone());
    if local.hour() < HOUR {
        return Ok(());
    }
    let day = local.date().to_string();
    if settings::get(&state.pool, SCANNED_ON).await?.as_deref() == Some(day.as_str()) {
        return Ok(());
    }
    let scanned = scan::run(state, None).await?;
    settings::set(&state.pool, SCANNED_ON, &day).await?;
    tracing::info!(scanned, "discovery scan finished");
    if !enabled(state).await? {
        return Ok(());
    }
    for id in portfolios::active_ids(&state.pool).await? {
        let Some(portfolio) = portfolios::get(&state.pool, id).await? else {
            continue;
        };
        if let Err(error) = review::run_portfolio(state, &portfolio).await {
            // The day is already marked, so the review waits for tomorrow rather
            // than spending a call a minute on the same failure.
            tracing::warn!(%error, portfolio = id, "the discovery review failed");
        }
    }
    Ok(())
}

/// Starts the scan job; its first check runs as soon as the job starts.
pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut every = tokio::time::interval(TICK);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            if let Err(error) = tick(&state).await {
                tracing::warn!(%error, "the discovery job failed");
            }
        }
    });
}
