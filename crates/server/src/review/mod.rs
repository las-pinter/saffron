//! The weekly risk review: each Sunday evening, every active portfolio's risk
//! figures and exposure beside last week's, the week's alerts, and a short AI
//! note, stored and pushed once.

mod facts;
mod run;
mod schedule;

pub use facts::{AlertCount, Facts, FigureChange, ShareChange};
pub use run::PURPOSE;
pub use schedule::{spawn, tick};

use axum::{Json, Router, extract::State, routing::get};
use saffron_db::{reviews, settings};
use serde::{Deserialize, Serialize};

use crate::{error::ApiResult, portfolios::guard::PortfolioAccess, state::AppState};

/// The setting that turns the weekly job on.
pub const ON: &str = "review.on";
/// How many reviews the history returns.
const HISTORY: i64 = 8;

/// Whether the weekly review job is on.
pub async fn enabled(state: &AppState) -> ApiResult<bool> {
    Ok(settings::get(&state.pool, ON)
        .await?
        .is_some_and(|value| value == "on"))
}

/// The routes about reviews, nested at `/portfolios/{portfolio_id}`.
pub fn routes() -> Router<AppState> {
    Router::new().route("/reviews", get(history))
}

/// `GET /api/portfolios/{portfolio_id}/reviews`: the newest reviews, newest
/// first.
pub async fn history(
    State(state): State<AppState>,
    access: PortfolioAccess,
) -> ApiResult<Json<Vec<ReviewView>>> {
    let stored = reviews::history(&state.pool, access.0.portfolio.id, HISTORY).await?;
    Ok(Json(
        stored.into_iter().filter_map(ReviewView::of).collect(),
    ))
}

/// A review as the API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewView {
    /// The Sunday it was written on.
    pub week: String,
    /// Its figures.
    pub facts: Facts,
    /// The AI note, when a provider wrote one.
    pub note: Option<String>,
    /// The model that wrote the note.
    pub model: Option<String>,
    /// When it was stored.
    pub created_at: String,
}

impl ReviewView {
    /// The review as shown, or `None` with a log line when its stored figures
    /// cannot be read.
    fn of(review: reviews::Review) -> Option<Self> {
        let facts = serde_json::from_str(&review.facts)
            .inspect_err(|error| {
                tracing::warn!(%error, review = review.id, "a stored review's facts are unreadable");
            })
            .ok()?;
        Some(Self {
            week: review.week,
            facts,
            note: review.note,
            model: review.model,
            created_at: review.created_at,
        })
    }
}
