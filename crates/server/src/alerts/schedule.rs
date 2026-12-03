//! The daily alert pass: once a local day, after [`HOUR`], and a day the server
//! missed is caught up at the first tick of the day after it.
//!
//! A portfolio that fails to evaluate is logged and skipped, and the day is marked
//! all the same, so one broken book cannot turn the tick into a minute-by-minute
//! retry of every portfolio.

use jiff::civil::Date;
use saffron_db::{alerts, settings};

use crate::{alerts::run_portfolio, error::ApiResult, state::AppState, users::record_audit};

/// The local hour the daily pass waits for.
pub const HOUR: i8 = 22;
/// How often the loop checks whether the day's pass is due.
pub const TICK: std::time::Duration = std::time::Duration::from_secs(60);
/// The settings key holding the last local day that had a pass.
pub const LAST_RUN_KEY: &str = "alerts.last_run_day";

/// Fires the due pass: today's once the local day has reached [`HOUR`], or the
/// last day that had none at the first tick after it.
pub async fn tick(state: &AppState) -> ApiResult<usize> {
    let local = state.clock.now().to_zoned_datetime(state.timezone.clone());
    let Some(day) = due_day(state, local.date(), local.hour()).await? else {
        return Ok(0);
    };
    let portfolios = alerts::portfolios_with_rules(&state.pool).await?;
    let mut fired = 0;
    let mut failure = None;
    let mut pushes = Vec::new();
    for portfolio_id in &portfolios {
        let Some(portfolio) = saffron_db::portfolios::get(&state.pool, *portfolio_id).await? else {
            continue;
        };
        match run_portfolio(state, &portfolio).await {
            Ok(alerts) => {
                fired += alerts.len();
                pushes.push((portfolio.name.clone(), alerts));
            }
            Err(error) => {
                tracing::warn!(
                    %error,
                    portfolio = portfolio_id,
                    "alert pass failed for a portfolio"
                );
                failure.get_or_insert(error);
            }
        }
    }
    settings::set(&state.pool, LAST_RUN_KEY, &day.to_string()).await?;
    let detail = serde_json::json!({ "portfolios": portfolios.len(), "fired": fired }).to_string();
    record_audit(
        state,
        saffron_db::audit::Entry {
            user_id: None,
            action: "alert.pass",
            target: None,
            detail: Some(&detail),
        },
    )
    .await;
    // Pushes come after the mark and the audit: a slow phone server must not hold
    // the day's pass open.
    for (name, alerts) in &pushes {
        crate::notify::deliver(state, name, alerts).await;
    }
    match failure {
        Some(error) => Err(error),
        None => Ok(fired),
    }
}

/// The day whose pass this tick fires, or `None` when none is due.
///
/// Today's pass waits for [`HOUR`]. A day that went by without one is caught up
/// at the first tick of the day after it; several missed days share that one
/// run, because a pass reads the data as it stands now.
async fn due_day(state: &AppState, today: Date, hour: i8) -> ApiResult<Option<Date>> {
    let yesterday = today.yesterday().unwrap_or(today);
    let Some(marked) = settings::get(&state.pool, LAST_RUN_KEY).await? else {
        return Ok((hour >= HOUR).then_some(today));
    };
    let Ok(marked) = marked.parse::<Date>() else {
        return Ok((hour >= HOUR).then_some(today));
    };
    // Only today's own mark says the day is done; a mark in the future (a clock
    // that ran ahead and was corrected) still lets today's pass run and replace
    // it.
    if marked == today {
        return Ok(None);
    }
    if hour >= HOUR {
        return Ok(Some(today));
    }
    if marked < yesterday {
        return Ok(Some(yesterday));
    }
    Ok(None)
}

/// Starts the daily pass loop until the process ends.
pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(TICK);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            match tick(&state).await {
                Ok(0) => {}
                Ok(fired) => tracing::info!(fired, "alert rules evaluated"),
                Err(error) => tracing::warn!(%error, "alert pass failed"),
            }
        }
    });
}
