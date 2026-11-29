//! The daily alert pass: once a local day, after [`HOUR`].
//!
//! A portfolio that fails to evaluate is logged and skipped, and the day is marked
//! all the same, so one broken book cannot turn the tick into a minute-by-minute
//! retry of every portfolio.

use saffron_db::{alerts, settings};

use crate::{alerts::run_portfolio, error::ApiResult, state::AppState, users::record_audit};

/// The local hour the daily pass waits for.
pub const HOUR: i8 = 22;
/// How often the loop checks whether the day's pass is due.
pub const TICK: std::time::Duration = std::time::Duration::from_secs(60);
/// The settings key holding the last local day that had a pass.
pub const LAST_RUN_KEY: &str = "alerts.last_run_day";

/// Fires the day's pass once the local day has reached [`HOUR`] and has not had one.
pub async fn tick(state: &AppState) -> ApiResult<usize> {
    let local = state.clock.now().to_zoned_datetime(state.timezone.clone());
    if local.hour() < HOUR {
        return Ok(0);
    }
    let day = local.date().to_string();
    if settings::get(&state.pool, LAST_RUN_KEY).await?.as_deref() == Some(day.as_str()) {
        return Ok(0);
    }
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
    settings::set(&state.pool, LAST_RUN_KEY, &day).await?;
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
