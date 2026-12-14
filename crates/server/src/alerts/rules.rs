//! The rule surface: the rule kinds, their API views, and the routes that list,
//! create, change, and delete them.

use axum::{Json, extract::State, http::StatusCode};
use saffron_db::{alerts, instruments};
use serde::{Deserialize, Serialize};

use crate::{
    auth::extract::CurrentUser,
    error::{ApiError, ApiResult},
    portfolios::guard::PortfolioAccess,
    request::{JsonBody, PathParam},
    state::AppState,
    users::record_audit,
};

use super::{Grade, RuleGrades, entry, grade::has_lower, threshold::check_threshold};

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
    /// A holding's weight is at least the threshold percent.
    Concentration,
    /// A held instrument's price is older than the freshness rules allow.
    StalePrice,
    /// A news item's impact on the position reaches the threshold.
    NewsImpact,
    /// The portfolio's benchmark fell at least the threshold percent over five
    /// trading days.
    MarketFall,
    /// The volatility index closed above the threshold.
    MarketVix,
    /// A stored formula evaluates to true; such a rule belongs to its formula.
    Formula,
    /// One of the portfolio's risk figures entered amber or red.
    RiskLevel,
    /// A stored outlook's 1-year chance of a 20% fall is above the threshold,
    /// in percent.
    OutlookFall,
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
            Self::NewsImpact => "news_impact",
            Self::MarketFall => "market_fall",
            Self::MarketVix => "market_vix",
            Self::Formula => "formula",
            Self::RiskLevel => "risk_level",
            Self::OutlookFall => "outlook_fall",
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
            "news_impact" => Some(Self::NewsImpact),
            "market_fall" => Some(Self::MarketFall),
            "market_vix" => Some(Self::MarketVix),
            "formula" => Some(Self::Formula),
            "risk_level" => Some(Self::RiskLevel),
            "outlook_fall" => Some(Self::OutlookFall),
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
        !matches!(self, Self::StalePrice | Self::Formula | Self::RiskLevel)
    }

    /// Whether a portfolio watches the kind with one rule at most: a market
    /// signal, its risk levels, or its outlooks.
    #[must_use]
    pub const fn is_single(self) -> bool {
        matches!(
            self,
            Self::MarketFall | Self::MarketVix | Self::RiskLevel | Self::OutlookFall
        )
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
    /// How far its alerts travel.
    pub grade: Grade,
    /// The grade of its weaker readings, for the kinds that grade two ways.
    pub lower_grade: Option<Grade>,
    /// When it was created.
    pub created_at: String,
    /// When it last changed.
    pub updated_at: String,
}

impl TryFrom<alerts::Rule> for RuleView {
    type Error = ApiError;

    fn try_from(rule: alerts::Rule) -> Result<Self, ApiError> {
        let kind = RuleKind::parse(&rule.kind)
            .ok_or_else(|| ApiError::internal(format!("stored rule kind `{}`", rule.kind)))?;
        Ok(Self {
            id: rule.id,
            kind,
            instrument_id: rule.instrument_id,
            threshold: rule.threshold,
            enabled: rule.enabled,
            grade: Grade::stored(&rule.grade)?,
            lower_grade: rule.lower_grade.as_deref().map(Grade::stored).transpose()?,
            created_at: rule.created_at,
            updated_at: rule.updated_at,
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
    /// The grade; the kind's default when absent.
    #[serde(default)]
    grade: Option<Grade>,
    /// The grade of weaker readings; the kind's default when absent.
    #[serde(default)]
    lower_grade: Option<Grade>,
}

/// Body of `PATCH /api/portfolios/{portfolio_id}/alerts/rules/{rule_id}`.
#[derive(Debug, Deserialize)]
pub struct UpdateRequest {
    #[serde(default)]
    threshold: Option<String>,
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    grade: Option<Grade>,
    #[serde(default)]
    lower_grade: Option<Grade>,
}

/// The grades a rule of `kind` ends with: `base` with the asked changes laid
/// over it. A lower grade is refused for a kind that grades one way.
fn grades_of(
    kind: RuleKind,
    base: RuleGrades,
    grade: Option<Grade>,
    lower: Option<Grade>,
) -> ApiResult<RuleGrades> {
    if lower.is_some() && !has_lower(kind) {
        return Err(ApiError::bad_request(
            "lower_grade_not_allowed",
            "only a news-impact or risk-level rule grades its weaker readings apart",
        ));
    }
    Ok(RuleGrades {
        grade: grade.unwrap_or(base.grade),
        lower: lower.or(base.lower),
    })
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

/// The refusal of a second news-impact rule on one portfolio.
fn rule_exists() -> ApiError {
    ApiError::conflict(
        "rule_exists",
        "this portfolio already has a news-impact rule; edit it instead",
    )
}

/// The refusal of a second rule of a kind a portfolio holds once.
fn single_rule_exists(kind: RuleKind) -> ApiError {
    let signal = match kind {
        RuleKind::MarketFall => "market fall",
        RuleKind::MarketVix => "volatility index",
        RuleKind::RiskLevel => "risk level",
        RuleKind::OutlookFall => "outlook fall",
        _ => "market",
    };
    ApiError::conflict(
        "rule_exists",
        format!("this portfolio already watches the {signal} signal; edit it instead"),
    )
}

/// The refusal to manage a formula's rule through the typed rule routes.
fn formula_rule_managed() -> ApiError {
    ApiError::bad_request(
        "formula_rule_managed",
        "a formula's alert is managed with the formula, not as a typed rule",
    )
}

/// `POST /api/portfolios/{portfolio_id}/alerts/rules`
pub async fn create_rule(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
    JsonBody(request): JsonBody<CreateRequest>,
) -> ApiResult<(StatusCode, Json<RuleView>)> {
    if request.kind == RuleKind::Formula {
        return Err(formula_rule_managed());
    }
    if request.kind.is_single()
        && alerts::has_kind(&state.pool, access.0.portfolio.id, request.kind.as_str()).await?
    {
        return Err(single_rule_exists(request.kind));
    }
    let threshold = check_threshold(request.kind, request.threshold.as_deref())?;
    let grades = grades_of(
        request.kind,
        RuleGrades::default_for(request.kind),
        request.grade,
        request.lower_grade,
    )?;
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
    // The editor and the readings expect one news-impact rule per portfolio;
    // the unique index refuses a second.
    let now = saffron_db::time::to_text(state.clock.now());
    let stored = alerts::create_rule(
        &state.pool,
        access.0.portfolio.id,
        request.kind.as_str(),
        request.instrument_id,
        threshold.as_deref(),
        grades.stored(),
        &now,
    )
    .await
    .map_err(|error| {
        if !saffron_db::is_unique_violation(&error) {
            return ApiError::from(error);
        }
        // A race past the check above meets the partial index; the message
        // names the signal it was about.
        if request.kind.is_single() {
            single_rule_exists(request.kind)
        } else {
            rule_exists()
        }
    })?;
    let detail = serde_json::json!({
        "kind": request.kind.as_str(),
        "instrument_id": request.instrument_id,
        "threshold": threshold,
        "grade": grades.grade,
        "lower_grade": grades.lower,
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
    if kind == RuleKind::Formula {
        return Err(formula_rule_managed());
    }
    if request.threshold.is_none()
        && request.enabled.is_none()
        && request.grade.is_none()
        && request.lower_grade.is_none()
    {
        return Err(ApiError::bad_request(
            "empty_update",
            "a change names the threshold, the enabled state, a grade, or more of them",
        ));
    }
    let threshold = match request.threshold.as_deref() {
        Some(text) => check_threshold(kind, Some(text))?,
        None => existing.threshold.clone(),
    };
    let enabled = request.enabled.unwrap_or(existing.enabled);
    let stored_grades = RuleGrades {
        grade: Grade::stored(&existing.grade)?,
        lower: existing
            .lower_grade
            .as_deref()
            .map(Grade::stored)
            .transpose()?,
    };
    let grades = grades_of(kind, stored_grades, request.grade, request.lower_grade)?;
    let now = saffron_db::time::to_text(state.clock.now());
    alerts::update_rule(
        &state.pool,
        access.0.portfolio.id,
        rule_id,
        threshold.as_deref(),
        enabled,
        grades.stored(),
        &now,
    )
    .await?;
    let rules = alerts::rule(&state.pool, access.0.portfolio.id, rule_id).await?;
    let stored = rules.ok_or_else(ApiError::not_found)?;
    let detail = serde_json::json!({
        "rule_id": rule_id,
        "threshold": threshold,
        "enabled": enabled,
        "grade": grades.grade,
        "lower_grade": grades.lower,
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
    let Some(existing) = alerts::rule(&state.pool, access.0.portfolio.id, rule_id).await? else {
        return Err(ApiError::not_found());
    };
    if RuleKind::parse(&existing.kind) == Some(RuleKind::Formula) {
        return Err(formula_rule_managed());
    }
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
