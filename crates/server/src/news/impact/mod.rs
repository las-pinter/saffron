//! News impact analysis: one AI reading per portfolio and item, and the alert a
//! high-impact reading raises.
//!
//! Each active portfolio with an enabled `news_impact` rule has its newest unread
//! items read, at most [`BATCH`] per run. A reading is stored once per item and
//! portfolio, so a story is analyzed and alerts at most once; the reading and its
//! alert land in one transaction. An answer that does not parse is logged and
//! skipped, and a spent budget stops the run.

pub mod alert;
pub mod reading;
pub mod run;
pub mod schedule;

pub use reading::{Reading, parse};
pub use schedule::{spawn, tick};

use run::{Context, read_item};

use axum::{Json, extract::State, routing::post};
use jiff::SignedDuration;
use saffron_db::{
    alerts::{self, Alert, Rule},
    audit, news,
    portfolios::Portfolio,
    time,
};
use serde::{Deserialize, Serialize};

use crate::{
    ai, alerts::RuleKind, auth::extract::CurrentUser, error::ApiResult,
    news::portfolio_instruments, portfolios::guard::PortfolioAccess, state::AppState,
    users::record_audit,
};

/// What an analysis call is logged under.
pub const PURPOSE: &str = "news_impact";
/// What one run reads.
pub const BATCH: i64 = 20;
/// How long a failed answer waits before it is asked again.
const RETRY_AFTER: SignedDuration = SignedDuration::from_hours(24);
/// The answer length one reading may take.
const MAX_TOKENS: u32 = 400;

/// What one portfolio's run did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Run {
    /// Readings stored.
    pub analyzed: usize,
    /// Whether the run stopped early because the provider could not answer:
    /// not configured, budget spent, rate limited, unavailable, or refused.
    pub stopped: bool,
    /// The alerts the readings raised.
    pub alerts: Vec<Alert>,
}

/// The body of a manual run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunView {
    /// Readings stored.
    pub analyzed: usize,
    /// Alerts raised.
    pub alerts: usize,
    /// Whether the run stopped because the provider could not answer.
    pub stopped: bool,
}

/// The routes about impact analysis, nested at `/portfolios/{portfolio_id}`.
pub fn routes() -> axum::Router<AppState> {
    axum::Router::new().route("/news/impact/run", post(run_now))
}

/// `POST /api/portfolios/{portfolio_id}/news/impact/run`: reads the newest
/// unread items now, without touching the day's mark.
pub async fn run_now(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
) -> ApiResult<Json<RunView>> {
    let run = run_portfolio(&state, &access.0.portfolio, Some(session.user.id)).await?;
    let detail = serde_json::json!({
        "analyzed": run.analyzed,
        "alerts": run.alerts.len(),
    })
    .to_string();
    record_audit(
        &state,
        audit::Entry {
            user_id: Some(session.user.id),
            action: "news.impact",
            target: Some(&access.0.portfolio.name),
            detail: Some(&detail),
        },
    )
    .await;
    Ok(Json(RunView {
        analyzed: run.analyzed,
        alerts: run.alerts.len(),
        stopped: run.stopped,
    }))
}

/// Reads `portfolio`'s newest unanalyzed items; a portfolio with no enabled
/// `news_impact` rule is skipped, so the feature spends nothing until it is on.
pub async fn run_portfolio(
    state: &AppState,
    portfolio: &Portfolio,
    user_id: Option<i64>,
) -> ApiResult<Run> {
    // One run at a time, so the daily run and a manual one cannot both pay for
    // the same items.
    let _run = state.news_impact_runs.lock().await;
    let rules = news_rules(state, portfolio.id).await?;
    if rules.is_empty() {
        return Ok(Run::default());
    }
    let held = portfolio_instruments(state, portfolio.id).await?;
    let retry_before = time::to_text(state.clock.now() - RETRY_AFTER);
    let pending = news::unanalyzed(&state.pool, portfolio.id, &held, BATCH, &retry_before).await?;
    if pending.is_empty() {
        return Ok(Run::default());
    }
    let lines = crate::positions::holding_lines(state, portfolio).await?;
    // The amounts in the prompt are the portfolio owner's, and the reading is
    // stored for everyone who can read the portfolio, so the owner's privacy
    // setting shapes it whoever asked for the run.
    let privacy = ai::privacy(state, portfolio.owner_id).await?;
    let context = Context {
        state,
        portfolio,
        rules: &rules,
        lines: &lines,
        privacy,
        user_id,
    };
    let mut run = Run::default();
    for (item, linked) in pending {
        let step = read_item(&context, &item, &linked).await?;
        if step.stopped {
            run.stopped = true;
            return Ok(run);
        }
        if step.analyzed {
            run.analyzed += 1;
        }
        if let Some(alert) = step.alert {
            run.alerts.push(alert);
        }
    }
    Ok(run)
}

/// The enabled `news_impact` rules of `portfolio_id`.
async fn news_rules(state: &AppState, portfolio_id: i64) -> ApiResult<Vec<Rule>> {
    Ok(alerts::enabled_rules(&state.pool, portfolio_id)
        .await?
        .into_iter()
        .filter(|rule| rule.kind == RuleKind::NewsImpact.as_str())
        .collect())
}
