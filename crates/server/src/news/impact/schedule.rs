//! The daily run: once a local day after [`HOUR`], every active portfolio with a
//! `news_impact` rule has its newest unread items read.

use std::time::Duration;

use saffron_db::{alerts, audit, portfolios, settings};
use serde_json::json;

use crate::{error::ApiResult, state::AppState, users::record_audit};

use super::run_portfolio;
use crate::alerts::RuleKind;

/// The local hour after which the daily run starts.
pub const HOUR: i8 = 6;
/// The local day the daily run last started.
pub const RAN_ON: &str = "news.impact_on";
/// How often the schedule checks whether the run is due.
const TICK: Duration = Duration::from_secs(60);

/// Runs the daily analysis for every active portfolio, once per local day after
/// [`HOUR`]; the mark is written before the first call, so a broken provider
/// cannot turn the run into a minute-by-minute retry.
pub async fn tick(state: &AppState) -> ApiResult<(usize, usize)> {
    let now = state.clock.now();
    let local = now.to_zoned_datetime(state.timezone.clone());
    if local.hour() < HOUR {
        return Ok((0, 0));
    }
    let day = local.date().to_string();
    if settings::get(&state.pool, RAN_ON).await?.as_deref() == Some(day.as_str()) {
        return Ok((0, 0));
    }
    settings::set(&state.pool, RAN_ON, &day).await?;
    let mut analyzed = 0;
    let mut fired = 0;
    // Only the portfolios that turned the feature on; the rest have nothing to
    // read and write no audit row.
    let with_rule =
        alerts::portfolios_with_kind(&state.pool, RuleKind::NewsImpact.as_str()).await?;
    for id in with_rule {
        let Some(portfolio) = portfolios::get(&state.pool, id).await? else {
            continue;
        };
        match run_portfolio(state, &portfolio, None).await {
            Ok(run) => {
                analyzed += run.analyzed;
                fired += run.alerts.len();
                if run.stopped {
                    break;
                }
            }
            Err(error) => tracing::warn!(portfolio = id, %error, "a news impact run failed"),
        }
    }
    if analyzed == 0 && fired == 0 {
        return Ok((0, 0));
    }
    let detail = json!({ "analyzed": analyzed, "alerts": fired }).to_string();
    record_audit(
        state,
        audit::Entry {
            user_id: None,
            action: "news.impact",
            target: None,
            detail: Some(&detail),
        },
    )
    .await;
    Ok((analyzed, fired))
}

/// Starts the daily analysis loop.
pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(TICK);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            match tick(&state).await {
                Ok((0, 0)) => {}
                Ok((analyzed, fired)) => {
                    tracing::info!(analyzed, fired, "news impact analyzed");
                }
                Err(error) => tracing::warn!(%error, "the news impact tick failed"),
            }
        }
    });
}
