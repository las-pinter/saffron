//! Alert rules over HTTP, and the daily pass that fires them.
//!
//! A rule belongs to one portfolio and watches for one condition: a price above or
//! below a number, a holding's daily move, the portfolio's drawdown from its peak,
//! an asset class drifting from its target, a holding growing past a share of the
//! book, or a held price going stale. The pass runs once a local day after
//! [`schedule::HOUR`]; a rule that fired within [`COOLDOWN_HOURS`] stays quiet, so the
//! same condition alerts one person once a day, not once a tick.

pub mod evaluate;
pub mod schedule;

pub use schedule::{LAST_RUN_KEY, spawn, tick};

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    routing::{delete, get, post},
};
use rust_decimal::Decimal;
use saffron_db::{
    alerts::{self, Alert, Rule},
    decimal, instruments,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::extract::CurrentUser,
    error::{ApiError, ApiResult},
    portfolios::{self, guard::PortfolioAccess},
    request::{JsonBody, PathParam, QueryParam},
    state::AppState,
    users::record_audit,
};

/// How long a rule stays quiet after firing for the same target.
pub const COOLDOWN_HOURS: i64 = 24;
/// How many alerts the inbox returns without a limit.
pub const DEFAULT_LIMIT: i64 = 50;
/// The most alerts the inbox returns.
pub const MAX_LIMIT: i64 = 200;

/// What a rule watches for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleKind {
    /// The price is above the threshold.
    PriceAbove,
    /// The price is below the threshold.
    PriceBelow,
    /// The holding moved at least the threshold percent in a day.
    DailyMove,
    /// The portfolio fell at least the threshold percent from its peak.
    Drawdown,
    /// An asset class is at least the threshold points from its target.
    Drift,
    /// A holding is at least the threshold percent of the book.
    Concentration,
    /// A held instrument's price is older than the freshness rules allow.
    StalePrice,
}

impl RuleKind {
    /// The name stored in the database.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PriceAbove => "price_above",
            Self::PriceBelow => "price_below",
            Self::DailyMove => "daily_move",
            Self::Drawdown => "drawdown",
            Self::Drift => "drift",
            Self::Concentration => "concentration",
            Self::StalePrice => "stale_price",
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        match text {
            "price_above" => Some(Self::PriceAbove),
            "price_below" => Some(Self::PriceBelow),
            "daily_move" => Some(Self::DailyMove),
            "drawdown" => Some(Self::Drawdown),
            "drift" => Some(Self::Drift),
            "concentration" => Some(Self::Concentration),
            "stale_price" => Some(Self::StalePrice),
            _ => None,
        }
    }

    /// Whether the rule names one instrument.
    #[must_use]
    pub const fn names_instrument(self) -> bool {
        matches!(self, Self::PriceAbove | Self::PriceBelow | Self::DailyMove)
    }

    /// Whether the rule compares against a threshold number.
    #[must_use]
    pub const fn has_threshold(self) -> bool {
        !matches!(self, Self::StalePrice)
    }
}

/// A rule as the API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleView {
    /// Row id.
    pub id: i64,
    /// What it watches for.
    pub kind: RuleKind,
    /// The security, for the rules that name one.
    pub instrument_id: Option<i64>,
    /// The number it compares against; absent for a stale-price rule.
    pub threshold: Option<String>,
    /// Whether the daily pass considers it.
    pub enabled: bool,
    /// Whether its alerts also go to the phone.
    pub push: bool,
    /// When it was created.
    pub created_at: String,
    /// When it last changed.
    pub updated_at: String,
}

impl TryFrom<Rule> for RuleView {
    type Error = ApiError;

    fn try_from(rule: Rule) -> Result<Self, ApiError> {
        let kind = RuleKind::parse(&rule.kind)
            .ok_or_else(|| ApiError::internal(format!("stored rule kind `{}`", rule.kind)))?;
        Ok(Self {
            id: rule.id,
            kind,
            instrument_id: rule.instrument_id,
            threshold: rule.threshold,
            enabled: rule.enabled,
            push: rule.push,
            created_at: rule.created_at,
            updated_at: rule.updated_at,
        })
    }
}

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
}

impl TryFrom<Alert> for AlertView {
    type Error = ApiError;

    fn try_from(alert: Alert) -> Result<Self, ApiError> {
        let kind = RuleKind::parse(&alert.kind)
            .ok_or_else(|| ApiError::internal(format!("stored alert kind `{}`", alert.kind)))?;
        Ok(Self {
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

/// Body of `POST /api/portfolios/{portfolio_id}/alerts/rules`.
#[derive(Debug, Deserialize)]
pub struct CreateRequest {
    kind: RuleKind,
    #[serde(default)]
    instrument_id: Option<i64>,
    #[serde(default)]
    threshold: Option<String>,
    #[serde(default = "push_on")]
    push: bool,
}

/// Body of `PATCH /api/portfolios/{portfolio_id}/alerts/rules/{rule_id}`.
#[derive(Debug, Deserialize)]
pub struct UpdateRequest {
    #[serde(default)]
    threshold: Option<String>,
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    push: Option<bool>,
}

/// A new rule pushes its alerts until its owner says otherwise.
fn push_on() -> bool {
    true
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
        .route("/alerts/rules", get(rules).post(create_rule))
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

/// `GET /api/portfolios/{portfolio_id}/alerts/rules`
pub async fn rules(
    State(state): State<AppState>,
    access: PortfolioAccess,
) -> ApiResult<Json<Vec<RuleView>>> {
    let stored = alerts::rules(&state.pool, access.0.portfolio.id).await?;
    Ok(Json(
        stored
            .into_iter()
            .map(RuleView::try_from)
            .collect::<ApiResult<Vec<_>>>()?,
    ))
}

/// `POST /api/portfolios/{portfolio_id}/alerts/rules`
pub async fn create_rule(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
    JsonBody(request): JsonBody<CreateRequest>,
) -> ApiResult<(StatusCode, Json<RuleView>)> {
    let threshold = check_threshold(request.kind, request.threshold.as_deref())?;
    match (request.kind.names_instrument(), request.instrument_id) {
        (true, None) => {
            return Err(ApiError::bad_request(
                "instrument_required",
                "this rule needs the instrument it watches",
            ));
        }
        (false, Some(_)) => {
            return Err(ApiError::bad_request(
                "instrument_not_allowed",
                "this rule watches the whole portfolio, not one instrument",
            ));
        }
        _ => {}
    }
    if let Some(id) = request.instrument_id
        && instruments::get(&state.pool, id).await?.is_none()
    {
        return Err(ApiError::bad_request(
            "unknown_instrument",
            "no instrument has that id",
        ));
    }
    let now = saffron_db::time::to_text(state.clock.now());
    let stored = alerts::create_rule(
        &state.pool,
        access.0.portfolio.id,
        request.kind.as_str(),
        request.instrument_id,
        threshold.as_deref(),
        request.push,
        &now,
    )
    .await?;
    let detail = serde_json::json!({
        "kind": request.kind.as_str(),
        "instrument_id": request.instrument_id,
        "threshold": threshold,
        "push": request.push,
    })
    .to_string();
    record_audit(
        &state,
        entry(&session.user, &access, "alert.rule_create", Some(&detail)),
    )
    .await;
    Ok((StatusCode::CREATED, Json(RuleView::try_from(stored)?)))
}

/// `PATCH /api/portfolios/{portfolio_id}/alerts/rules/{rule_id}`
pub async fn update_rule(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
    PathParam((_, rule_id)): PathParam<(i64, i64)>,
    JsonBody(request): JsonBody<UpdateRequest>,
) -> ApiResult<Json<RuleView>> {
    let Some(existing) = alerts::rule(&state.pool, access.0.portfolio.id, rule_id).await? else {
        return Err(ApiError::not_found());
    };
    let kind = RuleKind::parse(&existing.kind)
        .ok_or_else(|| ApiError::internal(format!("stored rule kind `{}`", existing.kind)))?;
    if request.threshold.is_none() && request.enabled.is_none() && request.push.is_none() {
        return Err(ApiError::bad_request(
            "empty_update",
            "a change names the threshold, the enabled state, the push flag, or more of them",
        ));
    }
    let threshold = match request.threshold.as_deref() {
        Some(text) => check_threshold(kind, Some(text))?,
        None => existing.threshold.clone(),
    };
    let enabled = request.enabled.unwrap_or(existing.enabled);
    let push = request.push.unwrap_or(existing.push);
    let now = saffron_db::time::to_text(state.clock.now());
    alerts::update_rule(
        &state.pool,
        access.0.portfolio.id,
        rule_id,
        threshold.as_deref(),
        enabled,
        push,
        &now,
    )
    .await?;
    let rules = alerts::rule(&state.pool, access.0.portfolio.id, rule_id).await?;
    let stored = rules.ok_or_else(ApiError::not_found)?;
    let detail = serde_json::json!({
        "rule_id": rule_id,
        "threshold": threshold,
        "enabled": enabled,
        "push": push,
    })
    .to_string();
    record_audit(
        &state,
        entry(&session.user, &access, "alert.rule_update", Some(&detail)),
    )
    .await;
    Ok(Json(RuleView::try_from(stored)?))
}

/// `DELETE /api/portfolios/{portfolio_id}/alerts/rules/{rule_id}`
pub async fn delete_rule(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
    PathParam((_, rule_id)): PathParam<(i64, i64)>,
) -> ApiResult<StatusCode> {
    if !alerts::delete_rule(&state.pool, access.0.portfolio.id, rule_id).await? {
        return Err(ApiError::not_found());
    }
    let detail = serde_json::json!({ "rule_id": rule_id }).to_string();
    record_audit(
        &state,
        entry(&session.user, &access, "alert.rule_delete", Some(&detail)),
    )
    .await;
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

/// Checks a threshold for `kind` and returns it as stored text.
fn check_threshold(kind: RuleKind, text: Option<&str>) -> ApiResult<Option<String>> {
    if !kind.has_threshold() {
        return if text.is_none() {
            Ok(None)
        } else {
            Err(ApiError::bad_request(
                "threshold_not_allowed",
                "this rule takes no threshold",
            ))
        };
    }
    let Some(text) = text else {
        return Err(ApiError::bad_request(
            "threshold_required",
            "this rule needs the number it compares against",
        ));
    };
    let value = decimal::from_text(text.trim()).map_err(|_| {
        ApiError::bad_request("invalid_threshold", "the threshold is not a decimal number")
    })?;
    if value <= Decimal::ZERO {
        return Err(ApiError::bad_request(
            "invalid_threshold",
            "the threshold is greater than zero",
        ));
    }
    Ok(Some(decimal::to_text(value)))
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
