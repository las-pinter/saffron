//! Discovery: the editable investable universe, each portfolio's watchlist, the
//! daily scan, and the AI review of the best candidates.

mod metrics;
mod review;
mod scan;
mod schedule;
pub mod seed;
mod universe;
mod view;

pub use schedule::{SCANNED_ON, spawn, tick};
pub use view::DiscoverView;

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{delete, get, post},
};
use saffron_db::{audit, discovery as store, instruments, settings, time};
use serde::{Deserialize, Serialize};

use crate::{
    auth::extract::{AdminUser, CurrentUser},
    error::{ApiError, ApiResult},
    portfolios::guard::PortfolioAccess,
    request::{JsonBody, PathParam},
    state::AppState,
    users::record_audit,
};

/// The setting that turns the daily AI review on; off until an administrator
/// turns it on, so the feature spends nothing until then.
pub const ON: &str = "discovery.on";

/// Whether the daily AI review is on.
pub async fn enabled(state: &AppState) -> ApiResult<bool> {
    Ok(settings::get(&state.pool, ON)
        .await?
        .is_some_and(|value| value == "on"))
}

/// The discovery routes nested at `/portfolios/{portfolio_id}`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/discover", get(show))
        .route("/discover/watchlist", post(watch))
        .route("/discover/watchlist/{instrument_id}", delete(unwatch))
}

/// The routes about the installation-wide universe, at the API root.
pub fn universe_routes() -> Router<AppState> {
    universe::routes()
}

/// The route that runs the scan on demand, at the API root.
pub fn scan_routes() -> Router<AppState> {
    Router::new().route("/discover/scan", post(scan_now))
}

/// What a manual scan stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScannedView {
    /// The instruments whose figures were stored.
    pub scanned: usize,
}

/// `POST /api/discover/scan`: scans now instead of waiting for the daily job.
async fn scan_now(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
) -> ApiResult<Json<ScannedView>> {
    Ok(Json(ScannedView {
        scanned: scan::run(&state, Some(admin.user.id)).await?,
    }))
}

/// `GET /api/portfolios/{portfolio_id}/discover`
async fn show(
    State(state): State<AppState>,
    access: PortfolioAccess,
) -> ApiResult<Json<DiscoverView>> {
    Ok(Json(view::discover(&state, &access.0.portfolio).await?))
}

/// Body of `POST /api/portfolios/{portfolio_id}/discover/watchlist`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WatchRequest {
    instrument_id: i64,
}

/// `POST /api/portfolios/{portfolio_id}/discover/watchlist`
async fn watch(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
    JsonBody(request): JsonBody<WatchRequest>,
) -> ApiResult<StatusCode> {
    let instrument = instruments::get(&state.pool, request.instrument_id)
        .await?
        .ok_or_else(|| ApiError::bad_request("unknown_instrument", "no instrument has that id"))?;
    let portfolio_id = access.0.portfolio.id;
    let inserted = store::watchlist_add(
        &state.pool,
        portfolio_id,
        instrument.id,
        &time::to_text(state.clock.now()),
    )
    .await?;
    if inserted {
        let entry = audit::Entry {
            user_id: Some(session.user.id),
            action: "discover.watch",
            target: Some(&instrument.name),
            detail: Some(&access.0.portfolio.name),
        };
        record_audit(&state, entry).await;
    }
    Ok(if inserted {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    })
}

/// `DELETE /api/portfolios/{portfolio_id}/discover/watchlist/{instrument_id}`
async fn unwatch(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
    PathParam((_, instrument_id)): PathParam<(i64, i64)>,
) -> ApiResult<StatusCode> {
    let portfolio_id = access.0.portfolio.id;
    if !store::watchlist_remove(&state.pool, portfolio_id, instrument_id).await? {
        return Err(ApiError::not_found());
    }
    let detail = serde_json::json!({ "instrument_id": instrument_id }).to_string();
    let entry = audit::Entry {
        user_id: Some(session.user.id),
        action: "discover.unwatch",
        target: Some(&access.0.portfolio.name),
        detail: Some(&detail),
    };
    record_audit(&state, entry).await;
    Ok(StatusCode::NO_CONTENT)
}
