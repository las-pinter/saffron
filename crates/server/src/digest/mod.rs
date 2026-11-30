//! The daily digest: one AI-written brief per active portfolio, stored for the
//! AI desk and pushed once through ntfy.

mod run;
mod schedule;

use run::{Run, run_portfolio, skip_key};

pub use schedule::{spawn, tick};

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use saffron_db::{audit, digests, settings};
use serde::{Deserialize, Serialize};

use crate::{
    auth::extract::CurrentUser,
    error::{ApiError, ApiResult},
    portfolios::guard::PortfolioAccess,
    state::AppState,
    users::record_audit,
};

/// The setting that turns the daily job on.
pub const ON: &str = "digest.on";
/// How many digests the history returns.
const HISTORY: i64 = 30;

/// Whether the daily digest job is on.
pub async fn enabled(state: &AppState) -> ApiResult<bool> {
    Ok(settings::get(&state.pool, ON)
        .await?
        .is_some_and(|value| value == "on"))
}

/// The routes about digests, nested at `/portfolios/{portfolio_id}`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/digest", get(latest))
        .route("/digest/history", get(history))
        .route("/digest/run", post(run_now))
}

/// `GET /api/portfolios/{portfolio_id}/digest`: the newest digest, when one exists.
pub async fn latest(
    State(state): State<AppState>,
    access: PortfolioAccess,
) -> ApiResult<Json<Option<DigestView>>> {
    Ok(Json(
        digests::latest(&state.pool, access.0.portfolio.id)
            .await?
            .map(DigestView::of),
    ))
}

/// `GET /api/portfolios/{portfolio_id}/digest/history`: the newest digests.
pub async fn history(
    State(state): State<AppState>,
    access: PortfolioAccess,
) -> ApiResult<Json<Vec<DigestView>>> {
    Ok(Json(
        digests::history(&state.pool, access.0.portfolio.id, HISTORY)
            .await?
            .into_iter()
            .map(DigestView::of)
            .collect(),
    ))
}

/// `POST /api/portfolios/{portfolio_id}/digest/run`: writes today's digest now,
/// replacing an earlier one.
pub async fn run_now(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
) -> ApiResult<Json<DigestView>> {
    let run = Run::Manual {
        user_id: session.user.id,
    };
    let digest = run_portfolio(&state, &access.0.portfolio, run)
        .await?
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "digest_missing",
                "the digest was not written",
            )
        })?;
    let detail = serde_json::json!({ "day": digest.day }).to_string();
    record_audit(
        &state,
        audit::Entry {
            user_id: Some(session.user.id),
            action: "digest.create",
            target: Some(&access.0.portfolio.name),
            detail: Some(&detail),
        },
    )
    .await;
    Ok(Json(DigestView::of(digest)))
}

/// A digest as the API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DigestView {
    /// The local day it covers.
    pub day: String,
    /// The brief.
    pub text: String,
    /// The model that wrote it.
    pub model: String,
    /// When it was stored.
    pub created_at: String,
}

impl DigestView {
    fn of(digest: digests::Digest) -> Self {
        Self {
            day: digest.day,
            text: digest.text,
            model: digest.model,
            created_at: digest.created_at,
        }
    }
}
