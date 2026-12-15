//! Alert rules over HTTP, and the daily pass that fires them.
//!
//! A rule belongs to one portfolio and watches for one condition: a price above or
//! below a number, a holding's daily move, the portfolio's drawdown from its peak,
//! an asset class drifting from its target, a holding's weight passing the
//! threshold, a held price going stale, or one of the two market signals: the
//! benchmark falling over five trading days, and the volatility index above its
//! level. The pass runs once a local day after
//! [`schedule::HOUR`]; a rule that fired within [`COOLDOWN_HOURS`] stays quiet, so the
//! same condition alerts one person once a day, not once a tick.

pub mod evaluate;
mod formula;
pub mod grade;
mod market;
pub mod outlook;
mod risk_level;
pub mod rules;
pub mod schedule;
mod threshold;

pub use grade::{Grade, RuleGrades};
pub use rules::{CreateRequest, RuleKind, RuleView, UpdateRequest};
use rules::{create_rule, delete_rule, rules as list_rules, update_rule};

pub use schedule::{LAST_RUN_KEY, spawn, tick};

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    routing::{delete, get, post},
};
use saffron_db::alerts::{self, Alert};
use serde::{Deserialize, Serialize};

use crate::{
    auth::extract::CurrentUser,
    error::{ApiError, ApiResult},
    portfolios::{self, guard::PortfolioAccess},
    request::{PathParam, QueryParam},
    state::AppState,
    users::record_audit,
};

/// How long a rule stays quiet after firing for the same target.
pub const COOLDOWN_HOURS: i64 = 24;

/// The rules every portfolio starts with and their default thresholds: the
/// benchmark falling 7% over five trading days, the volatility index closing
/// above 30, its risk figures entering amber or red, and an outlook's 1-year
/// chance of a 20% fall above 50%. The migrations `0027_market_rules.sql` and
/// `0030_risk_and_outlook_rules.sql` carry the same values for the portfolios
/// stored before them.
pub(crate) const STARTING_RULES: [(RuleKind, Option<&str>); 4] = [
    (RuleKind::MarketFall, Some("7")),
    (RuleKind::MarketVix, Some("30")),
    (RuleKind::RiskLevel, None),
    (RuleKind::OutlookFall, Some("50")),
];

/// The smallest impact a new `news_impact` rule alerts on when none is given.
pub const DEFAULT_IMPACT: i64 = 4;
/// How many alerts the inbox returns without a limit.
pub const DEFAULT_LIMIT: i64 = 50;
/// The most alerts the inbox returns.
pub const MAX_LIMIT: i64 = 200;

/// An alert as the API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertView {
    /// Row id.
    pub id: i64,
    /// The rule that fired.
    pub rule_id: i64,
    /// What the rule watches for.
    pub kind: RuleKind,
    /// The portfolio.
    pub portfolio_id: i64,
    /// The security it fired for, when it names one.
    pub instrument_id: Option<i64>,
    /// An asset class key, a price date, or another qualifier.
    pub detail: Option<String>,
    /// The security's display name, when it names one.
    pub instrument_name: Option<String>,
    /// The security's price currency, when it names one.
    pub instrument_currency: Option<String>,
    /// The measured value, as decimal text.
    pub value: String,
    /// The rule's threshold when it fired.
    pub threshold: Option<String>,
    /// When it fired.
    pub fired_at: String,
    /// When it was read, if it has been.
    pub read_at: Option<String>,
    /// The grade it was raised with.
    pub grade: Grade,
}

impl TryFrom<Alert> for AlertView {
    type Error = ApiError;

    fn try_from(alert: Alert) -> Result<Self, ApiError> {
        let kind = RuleKind::parse(&alert.kind)
            .ok_or_else(|| ApiError::internal(format!("stored alert kind `{}`", alert.kind)))?;
        let grade = Grade::stored(&alert.grade)?;
        Ok(Self {
            grade,
            id: alert.id,
            rule_id: alert.rule_id,
            kind,
            portfolio_id: alert.portfolio_id,
            instrument_id: alert.instrument_id,
            detail: alert.detail,
            instrument_name: alert.instrument_name,
            instrument_currency: alert.instrument_currency,
            value: alert.value,
            threshold: alert.threshold,
            fired_at: alert.fired_at,
            read_at: alert.read_at,
        })
    }
}

/// The unread count the bell shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnreadView {
    /// Alerts not read yet.
    pub count: i64,
}

/// Query of `GET /api/portfolios/{portfolio_id}/alerts`.
#[derive(Debug, Deserialize)]
pub struct InboxQuery {
    #[serde(default)]
    limit: Option<i64>,
    /// List only the alerts nobody has read yet.
    #[serde(default)]
    unread: Option<bool>,
}

/// The routes about alerts, nested at `/portfolios/{portfolio_id}`; the portfolio
/// guard covers every one of them.
pub fn routes() -> axum::Router<AppState> {
    axum::Router::new()
        .route("/alerts", get(inbox))
        .route("/alerts/unread", get(unread))
        .route("/alerts/read", post(mark_all_read))
        .route("/alerts/{alert_id}/read", post(mark_one_read))
        .route("/alerts/run", post(run))
        .route("/alerts/rules", get(list_rules).post(create_rule))
        .route(
            "/alerts/rules/{rule_id}",
            delete(delete_rule).patch(update_rule),
        )
}

/// `GET /api/portfolios/{portfolio_id}/alerts`
pub async fn inbox(
    State(state): State<AppState>,
    access: PortfolioAccess,
    QueryParam(query): QueryParam<InboxQuery>,
) -> ApiResult<Json<Vec<AlertView>>> {
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let stored = alerts::recent(
        &state.pool,
        access.0.portfolio.id,
        limit,
        query.unread.unwrap_or(false),
    )
    .await?;
    Ok(Json(
        stored
            .into_iter()
            .map(AlertView::try_from)
            .collect::<ApiResult<Vec<_>>>()?,
    ))
}

/// `GET /api/portfolios/{portfolio_id}/alerts/unread`: the bell's count.
pub async fn unread(
    State(state): State<AppState>,
    access: PortfolioAccess,
) -> ApiResult<Json<UnreadView>> {
    Ok(Json(UnreadView {
        count: alerts::unread_count(&state.pool, access.0.portfolio.id).await?,
    }))
}

/// `POST /api/portfolios/{portfolio_id}/alerts/read`: marks every alert read.
pub async fn mark_all_read(
    State(state): State<AppState>,
    access: PortfolioAccess,
) -> ApiResult<StatusCode> {
    let at = saffron_db::time::to_text(state.clock.now());
    alerts::mark_all_read(&state.pool, access.0.portfolio.id, &at).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/portfolios/{portfolio_id}/alerts/{alert_id}/read`
pub async fn mark_one_read(
    State(state): State<AppState>,
    access: PortfolioAccess,
    PathParam((_, alert_id)): PathParam<(i64, i64)>,
) -> ApiResult<StatusCode> {
    let at = saffron_db::time::to_text(state.clock.now());
    if !alerts::mark_read(&state.pool, access.0.portfolio.id, alert_id, &at).await? {
        return Err(ApiError::not_found());
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/portfolios/{portfolio_id}/alerts/run`: evaluates the rules now,
/// without touching the day's mark.
pub async fn run(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
) -> ApiResult<Json<Vec<AlertView>>> {
    let fired = run_portfolio(&state, &access.0.portfolio).await?;
    let detail = serde_json::json!({ "fired": fired.len() }).to_string();
    record_audit(
        &state,
        entry(&session.user, &access, "alert.run", Some(&detail)),
    )
    .await;
    crate::notify::deliver(&state, &access.0.portfolio.name, &fired).await;
    Ok(Json(
        fired
            .into_iter()
            .map(AlertView::try_from)
            .collect::<ApiResult<Vec<_>>>()?,
    ))
}

/// Evaluates `portfolio`'s rules now and returns the alerts it stored.
pub async fn run_portfolio(
    state: &AppState,
    portfolio: &saffron_db::portfolios::Portfolio,
) -> ApiResult<Vec<Alert>> {
    evaluate::portfolio(state, portfolio).await
}

/// An audit entry about this portfolio, with `detail`.
pub(crate) fn entry<'a>(
    user: &'a saffron_db::users::User,
    access: &'a PortfolioAccess,
    action: &'a str,
    detail: Option<&'a str>,
) -> saffron_db::audit::Entry<'a> {
    portfolios::entry(user, &access.0, action, detail)
}
