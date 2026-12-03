//! The daily scan: six-month return and worst drawdown for every instrument the
//! universe and the watchlists cover.

use jiff::Span;
use saffron_db::{audit, decimal, discovery, prices, time};

use crate::{
    error::{ApiError, ApiResult},
    state::AppState,
    users::record_audit,
};

use super::metrics::{self, Close};

/// How far back the metrics window reaches.
const WINDOW_MONTHS: i64 = 6;

/// Scans every instrument the universe and the watchlists name, stores the
/// metrics of those with prices, and returns how many were stored.
pub async fn run(state: &AppState, user_id: Option<i64>) -> ApiResult<usize> {
    // A manual press and the daily pass share this lock, so they cannot scan the
    // same instruments at once.
    let _one_scan = state.scan_runs.lock().await;
    let now = state.clock.now();
    let local = now.to_zoned_datetime(state.timezone.clone());
    let day = local.date();
    let start = day
        .checked_sub(Span::new().months(WINDOW_MONTHS))
        .map_err(|error| ApiError::internal(format!("cannot place the window start: {error}")))?;
    let mut stored = 0;
    for instrument_id in discovery::scanned_ids(&state.pool).await? {
        let closes: Vec<Close> = prices::history(&state.pool, instrument_id, start)
            .await?
            .into_iter()
            .map(|price| Close {
                date: price.date,
                value: price.close,
            })
            .collect();
        let Some(found) = metrics::compute(&closes, start) else {
            // The window no longer holds two closes: an old figure must not
            // outlive the prices behind it.
            discovery::clear_scan(&state.pool, instrument_id).await?;
            continue;
        };
        let scan = discovery::Scan {
            day: day.to_string(),
            return_6m: decimal::to_text(found.return_6m.round_dp(4)),
            drawdown: decimal::to_text(found.drawdown.round_dp(4)),
            as_of: found.as_of.to_string(),
            checked_at: time::to_text(now),
        };
        discovery::record_scan(&state.pool, instrument_id, &scan).await?;
        stored += 1;
    }
    let detail = serde_json::json!({ "scanned": stored }).to_string();
    record_audit(
        state,
        audit::Entry {
            user_id,
            action: "discovery.scan",
            target: None,
            detail: Some(&detail),
        },
    )
    .await;
    Ok(stored)
}
