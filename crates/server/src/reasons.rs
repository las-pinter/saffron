//! A holding's written reason over HTTP: what the owner holds it for, whether
//! that still holds, and the day it stopped.

use axum::{Json, extract::State, http::StatusCode};
use jiff::civil::Date;
use saffron_db::{instruments, reasons};
use serde::{Deserialize, Serialize};

use crate::{
    auth::extract::CurrentUser,
    error::{ApiError, ApiResult},
    portfolios::{self, guard::PortfolioAccess},
    request::{JsonBody, PathParam},
    state::AppState,
    users::record_audit,
};

/// The longest reason, in characters.
pub const MAX_REASON_CHARS: usize = 1000;

/// A holding's reason as the API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReasonView {
    /// The instrument the reason is about.
    pub instrument_id: i64,
    /// The text, or `null` when none was written.
    pub reason: Option<String>,
    /// The day it was marked broken, or `null` while it holds.
    pub broken_at: Option<String>,
    /// When it last changed, or `null` when none was written.
    pub updated_at: Option<String>,
}

impl ReasonView {
    /// A holding with no reason, so the page shows the editor rather than an
    /// empty error.
    #[must_use]
    pub fn empty(instrument_id: i64) -> Self {
        Self {
            instrument_id,
            reason: None,
            broken_at: None,
            updated_at: None,
        }
    }
}

/// Body of `PUT /api/portfolios/{id}/instruments/{instrument_id}/reason`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReasonRequest {
    /// The text.
    pub reason: String,
    /// Whether the reason no longer holds.
    #[serde(default)]
    pub broken: bool,
}

/// `GET /api/portfolios/{portfolio_id}/instruments/{instrument_id}/reason`
pub async fn show(
    State(state): State<AppState>,
    access: PortfolioAccess,
    PathParam((_, instrument)): PathParam<(i64, i64)>,
) -> ApiResult<Json<ReasonView>> {
    ensure_known(&state, instrument).await?;
    let stored = reasons::of(&state.pool, access.0.portfolio.id, instrument).await?;
    Ok(Json(view(instrument, stored.as_ref())))
}

/// `PUT /api/portfolios/{portfolio_id}/instruments/{instrument_id}/reason`:
/// writes the reason, or changes only whether it is broken.
pub async fn save(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
    PathParam((_, instrument)): PathParam<(i64, i64)>,
    JsonBody(request): JsonBody<ReasonRequest>,
) -> ApiResult<Json<ReasonView>> {
    ensure_known(&state, instrument).await?;
    let portfolio = &access.0.portfolio;
    let reason = request.reason.trim();
    if reason.is_empty() {
        return Err(ApiError::bad_request(
            "invalid_reason",
            "a reason is not blank",
        ));
    }
    if reason.chars().count() > MAX_REASON_CHARS {
        return Err(ApiError::bad_request(
            "invalid_reason",
            format!("a reason is at most {MAX_REASON_CHARS} characters"),
        ));
    }
    let today = day(&state);
    let stored = reasons::of(&state.pool, portfolio.id, instrument).await?;
    // Marking keeps the day it was first marked; editing the words does not
    // silently re-open a decision, and restoring clears the day.
    let broken_at = if request.broken {
        stored
            .as_ref()
            .and_then(|row| row.broken_at)
            .or(Some(today))
    } else {
        None
    };
    reasons::save(
        &state.pool,
        portfolio.id,
        instrument,
        reason,
        broken_at,
        state.clock.now(),
    )
    .await?;
    let detail = serde_json::json!({
        "instrument_id": instrument,
        "broken_at": broken_at.map(|day| day.to_string()),
    })
    .to_string();
    record_audit(
        &state,
        portfolios::entry(
            &session.user,
            &access.0,
            "portfolio.holding_reason",
            Some(&detail),
        ),
    )
    .await;
    let saved = reasons::of(&state.pool, portfolio.id, instrument).await?;
    Ok(Json(view(instrument, saved.as_ref())))
}

/// `DELETE /api/portfolios/{portfolio_id}/instruments/{instrument_id}/reason`:
/// removes it; whether one stood.
pub async fn clear(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
    PathParam((_, instrument)): PathParam<(i64, i64)>,
) -> ApiResult<StatusCode> {
    let portfolio = &access.0.portfolio;
    if !reasons::remove(&state.pool, portfolio.id, instrument).await? {
        return Err(ApiError::not_found());
    }
    let detail = serde_json::json!({ "instrument_id": instrument }).to_string();
    record_audit(
        &state,
        portfolios::entry(
            &session.user,
            &access.0,
            "portfolio.holding_reason_clear",
            Some(&detail),
        ),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

/// The view of `stored`, or the empty one.
fn view(instrument: i64, stored: Option<&reasons::Reason>) -> ReasonView {
    match stored {
        Some(row) => ReasonView {
            instrument_id: instrument,
            reason: Some(row.reason.clone()),
            broken_at: row.broken_at.map(|day| day.to_string()),
            updated_at: Some(row.updated_at.to_string()),
        },
        None => ReasonView::empty(instrument),
    }
}

/// Refuses an instrument the installation does not know.
async fn ensure_known(state: &AppState, instrument: i64) -> ApiResult<()> {
    if instruments::get(&state.pool, instrument).await?.is_none() {
        return Err(ApiError::not_found());
    }
    Ok(())
}

/// The day's civil date in the installation's zone.
fn day(state: &AppState) -> Date {
    state
        .clock
        .now()
        .to_zoned_datetime(state.timezone.clone())
        .date()
}
