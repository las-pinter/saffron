//! The formula routes: list, create, change, delete, preview, and the values
//! each definition reads now.

use std::collections::BTreeMap;

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    routing::{get, patch, post},
};
use saffron_core::formula::{Formula as Expression, Scope};
use saffron_db::{
    alerts::{self, Rule},
    formulas::{self, AlertSettings, AlertUpdate, FormulaUpdate, NewFormula},
    portfolios::Portfolio,
};

use super::{
    context::{Contexts, contexts},
    model::{
        CreateRequest, FormulaFormat, FormulaSchemaView, FormulaScope, FormulaValueView,
        FormulaView, ListQuery, PreviewRequest, PreviewView, UpdateRequest,
    },
    validation::{MAX_FORMULAS, check_description, check_expression, check_name, nothing_enabled},
};
use crate::{
    alerts::{Grade, RuleGrades, RuleKind},
    auth::extract::CurrentUser,
    error::{ApiError, ApiResult},
    portfolios::{entry, guard::PortfolioAccess},
    request::{JsonBody, PathParam, QueryParam},
    state::AppState,
    users::record_audit,
};

/// The routes about formulas, nested at `/portfolios/{portfolio_id}`; the
/// portfolio guard covers every one of them.
pub fn routes() -> axum::Router<AppState> {
    axum::Router::new()
        .route("/formulas", get(list).post(create))
        .route("/formulas/schema", get(schema))
        .route("/formulas/preview", post(preview))
        .route("/formulas/suggest", post(super::suggest::suggest))
        .route("/formulas/{formula_id}", patch(update).delete(delete))
}

/// `GET /api/portfolios/{portfolio_id}/formulas`
pub async fn list(
    State(state): State<AppState>,
    access: PortfolioAccess,
    QueryParam(query): QueryParam<ListQuery>,
) -> ApiResult<Json<Vec<FormulaView>>> {
    let portfolio = &access.0.portfolio;
    let stored = formulas::list(&state.pool, portfolio.id).await?;
    let rules = alerts::formula_rules(&state.pool, portfolio.id).await?;
    Ok(Json(
        views(&state, portfolio, stored, &rules, query.instrument_id).await?,
    ))
}

/// `POST /api/portfolios/{portfolio_id}/formulas`
pub async fn create(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
    JsonBody(request): JsonBody<CreateRequest>,
) -> ApiResult<(StatusCode, Json<FormulaView>)> {
    let portfolio = &access.0.portfolio;
    let name = check_name(&request.name)?;
    let description = check_description(&request.description)?;
    check_expression(request.scope.engine(), &request.expression)?;
    if formulas::count(&state.pool, portfolio.id).await? >= MAX_FORMULAS {
        return Err(ApiError::bad_request(
            "formula_limit",
            format!("a portfolio holds at most {MAX_FORMULAS} formulas"),
        ));
    }
    let alert = request
        .alert
        .as_ref()
        .filter(|alert| alert.enabled)
        .map(|alert| AlertSettings {
            grade: alert
                .grade
                .unwrap_or(RuleGrades::default_for(RuleKind::Formula).grade)
                .as_str(),
        });
    if !request.show_as_metric && alert.is_none() {
        return Err(nothing_enabled());
    }
    let now = saffron_db::time::to_text(state.clock.now());
    let new = NewFormula {
        portfolio_id: portfolio.id,
        created_by: Some(session.user.id),
        name: &name,
        scope: request.scope.as_str(),
        expression: &request.expression,
        description: &description,
        format: request.format.as_str(),
        show_as_metric: request.show_as_metric,
        alert,
    };
    let stored = formulas::create(&state.pool, &new, &now)
        .await
        .map_err(duplicate_name)?;
    let rule = alerts::formula_rule(&state.pool, portfolio.id, stored.id).await?;
    let detail = serde_json::json!({
        "formula_id": stored.id,
        "name": stored.name,
        "scope": stored.scope,
        "format": stored.format,
        "show_as_metric": stored.show_as_metric,
    })
    .to_string();
    record_audit(
        &state,
        entry(&session.user, &access.0, "formula.create", Some(&detail)),
    )
    .await;
    if let Some(rule) = &rule {
        let detail = serde_json::json!({
            "rule_id": rule.id,
            "formula_id": stored.id,
            "grade": rule.grade,
        })
        .to_string();
        record_audit(
            &state,
            entry(&session.user, &access.0, "alert.rule_create", Some(&detail)),
        )
        .await;
    }
    let view = one_view(&state, portfolio, stored, rule, None).await?;
    Ok((StatusCode::CREATED, Json(view)))
}

/// `PATCH /api/portfolios/{portfolio_id}/formulas/{formula_id}`
pub async fn update(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
    PathParam((_, formula_id)): PathParam<(i64, i64)>,
    JsonBody(request): JsonBody<UpdateRequest>,
) -> ApiResult<Json<FormulaView>> {
    let portfolio = &access.0.portfolio;
    if request.name.is_none()
        && request.scope.is_none()
        && request.expression.is_none()
        && request.description.is_none()
        && request.format.is_none()
        && request.show_as_metric.is_none()
        && request.alert.is_none()
    {
        return Err(ApiError::bad_request(
            "empty_update",
            "a change names at least one field",
        ));
    }
    let Some(stored) = formulas::get(&state.pool, portfolio.id, formula_id).await? else {
        return Err(ApiError::not_found());
    };
    let existing_rule = alerts::formula_rule(&state.pool, portfolio.id, formula_id).await?;
    let change = merged(&stored, &request, existing_rule.as_ref())?;

    let now = saffron_db::time::to_text(state.clock.now());
    let update = FormulaUpdate {
        name: &change.name,
        scope: change.scope.as_str(),
        expression: &change.expression,
        description: &change.description,
        format: change.format.as_str(),
        show_as_metric: change.show_as_metric,
    };
    let Some(stored) = formulas::update(
        &state.pool,
        portfolio.id,
        formula_id,
        &update,
        change.alert,
        &now,
    )
    .await
    .map_err(duplicate_name)?
    else {
        return Err(ApiError::not_found());
    };
    let detail = serde_json::json!({
        "formula_id": stored.id,
        "name": stored.name,
        "scope": stored.scope,
        "format": stored.format,
        "show_as_metric": stored.show_as_metric,
    })
    .to_string();
    record_audit(
        &state,
        entry(&session.user, &access.0, "formula.update", Some(&detail)),
    )
    .await;
    let rule = alerts::formula_rule(&state.pool, portfolio.id, formula_id).await?;
    if let Some(alert) = change.alert {
        let action = if existing_rule.is_none() && alert.enabled {
            "alert.rule_create"
        } else if existing_rule.is_some() {
            "alert.rule_update"
        } else {
            ""
        };
        if !action.is_empty() {
            let detail = serde_json::json!({
                "rule_id": rule.as_ref().map(|rule| rule.id),
                "formula_id": formula_id,
                "enabled": alert.enabled,
                "grade": alert.grade,
            })
            .to_string();
            record_audit(
                &state,
                entry(&session.user, &access.0, action, Some(&detail)),
            )
            .await;
        }
    }
    Ok(Json(one_view(&state, portfolio, stored, rule, None).await?))
}

/// A merged update: the stored fields the request did not name, and the checks
/// the result passes before it is written.
struct Merged {
    name: String,
    scope: FormulaScope,
    expression: String,
    description: String,
    format: FormulaFormat,
    show_as_metric: bool,
    alert: Option<AlertUpdate>,
}

/// Merges an update request into `stored` and checks the result.
fn merged(
    stored: &formulas::Formula,
    request: &UpdateRequest,
    existing_rule: Option<&Rule>,
) -> ApiResult<Merged> {
    let scope = match request.scope {
        Some(scope) => scope,
        None => FormulaScope::parse(&stored.scope).ok_or_else(|| {
            ApiError::internal(format!("stored formula scope `{}`", stored.scope))
        })?,
    };
    let format = match request.format {
        Some(format) => format,
        None => FormulaFormat::parse(&stored.format).ok_or_else(|| {
            ApiError::internal(format!("stored formula format `{}`", stored.format))
        })?,
    };
    let name = match &request.name {
        Some(name) => check_name(name)?,
        None => stored.name.clone(),
    };
    let description = match &request.description {
        Some(description) => check_description(description)?,
        None => stored.description.clone(),
    };
    let expression = request
        .expression
        .clone()
        .unwrap_or_else(|| stored.expression.clone());
    check_expression(scope.engine(), &expression)?;
    let show_as_metric = request.show_as_metric.unwrap_or(stored.show_as_metric);
    // A grade the request leaves out stays as stored, or starts at the default.
    let kept_grade = match existing_rule {
        Some(rule) => Grade::stored(&rule.grade)?,
        None => RuleGrades::default_for(RuleKind::Formula).grade,
    };
    let alert = request.alert.as_ref().map(|change| AlertUpdate {
        enabled: change
            .enabled
            .unwrap_or_else(|| existing_rule.is_some_and(|rule| rule.enabled)),
        grade: change.grade.unwrap_or(kept_grade).as_str(),
    });
    let alert_enabled = alert.as_ref().map_or_else(
        || existing_rule.is_some_and(|rule| rule.enabled),
        |change| change.enabled,
    );
    if !show_as_metric && !alert_enabled {
        return Err(nothing_enabled());
    }
    Ok(Merged {
        name,
        scope,
        expression,
        description,
        format,
        show_as_metric,
        alert,
    })
}

/// `DELETE /api/portfolios/{portfolio_id}/formulas/{formula_id}`
pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
    PathParam((_, formula_id)): PathParam<(i64, i64)>,
) -> ApiResult<StatusCode> {
    let portfolio = &access.0.portfolio;
    let Some(stored) = formulas::get(&state.pool, portfolio.id, formula_id).await? else {
        return Err(ApiError::not_found());
    };
    let rule = alerts::formula_rule(&state.pool, portfolio.id, formula_id).await?;
    if !formulas::delete(&state.pool, portfolio.id, formula_id).await? {
        return Err(ApiError::not_found());
    }
    let detail = serde_json::json!({
        "formula_id": stored.id,
        "name": stored.name,
    })
    .to_string();
    record_audit(
        &state,
        entry(&session.user, &access.0, "formula.delete", Some(&detail)),
    )
    .await;
    if let Some(rule) = rule {
        let detail = serde_json::json!({
            "rule_id": rule.id,
            "formula_id": stored.id,
            "cascade": true,
        })
        .to_string();
        record_audit(
            &state,
            entry(&session.user, &access.0, "alert.rule_delete", Some(&detail)),
        )
        .await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/portfolios/{portfolio_id}/formulas/schema`
pub async fn schema() -> Json<FormulaSchemaView> {
    Json(super::model::schema())
}

/// `POST /api/portfolios/{portfolio_id}/formulas/preview`
pub async fn preview(
    State(state): State<AppState>,
    access: PortfolioAccess,
    JsonBody(request): JsonBody<PreviewRequest>,
) -> ApiResult<Json<PreviewView>> {
    let expression = check_expression(request.scope.engine(), &request.expression)?;
    let holding = request.scope.engine() == Scope::Holding;
    let contexts = contexts(&state, &access.0.portfolio, holding).await?;
    let values = match request.scope.engine() {
        Scope::Portfolio => vec![FormulaValueView::of_result(
            None,
            expression.evaluate(&contexts.portfolio),
        )],
        Scope::Holding => {
            let Some(instrument_id) = request.instrument_id else {
                return Err(ApiError::bad_request(
                    "instrument_required",
                    "a holding formula previews against one instrument",
                ));
            };
            holding_values(&expression, &contexts, instrument_id)
        }
    };
    Ok(Json(PreviewView { values }))
}

/// The views of `stored`, with one shared context read.
async fn views(
    state: &AppState,
    portfolio: &Portfolio,
    stored: Vec<formulas::Formula>,
    rules: &[Rule],
    instrument_id: Option<i64>,
) -> ApiResult<Vec<FormulaView>> {
    if stored.is_empty() {
        return Ok(Vec::new());
    }
    let holding = stored
        .iter()
        .any(|formula| Scope::parse(&formula.scope) == Some(Scope::Holding));
    let contexts = contexts(state, portfolio, holding).await?;
    let mut by_formula: BTreeMap<i64, &Rule> = BTreeMap::new();
    for rule in rules {
        if let Some(formula_id) = rule.formula_id {
            by_formula.insert(formula_id, rule);
        }
    }
    let mut views = Vec::with_capacity(stored.len());
    for formula in stored {
        let rule = by_formula.get(&formula.id).copied();
        let values = values_of(&formula, &contexts, instrument_id);
        views.push(FormulaView::new(formula, rule, values)?);
    }
    Ok(views)
}

/// One stored formula's view, with its own context read.
async fn one_view(
    state: &AppState,
    portfolio: &Portfolio,
    stored: formulas::Formula,
    rule: Option<Rule>,
    instrument_id: Option<i64>,
) -> ApiResult<FormulaView> {
    let holding = Scope::parse(&stored.scope) == Some(Scope::Holding);
    let contexts = contexts(state, portfolio, holding).await?;
    let values = values_of(&stored, &contexts, instrument_id);
    FormulaView::new(stored, rule.as_ref(), values)
}

/// One stored formula's values: the portfolio's, or the named instrument's
/// holdings.
fn values_of(
    formula: &formulas::Formula,
    contexts: &Contexts,
    instrument_id: Option<i64>,
) -> Vec<FormulaValueView> {
    let Some(scope) = FormulaScope::parse(&formula.scope) else {
        return vec![FormulaValueView::unavailable(
            None,
            "the stored scope is unknown",
        )];
    };
    let expression = match Expression::parse(scope.engine(), &formula.expression) {
        Ok(expression) => expression,
        Err(error) => return vec![FormulaValueView::unavailable(None, &error.to_string())],
    };
    match scope.engine() {
        Scope::Portfolio => vec![FormulaValueView::of_result(
            None,
            expression.evaluate(&contexts.portfolio),
        )],
        Scope::Holding => instrument_id.map_or_else(Vec::new, |instrument_id| {
            holding_values(&expression, contexts, instrument_id)
        }),
    }
}

/// The expression's value in each position that holds `instrument_id`.
fn holding_values(
    expression: &Expression,
    contexts: &Contexts,
    instrument_id: i64,
) -> Vec<FormulaValueView> {
    contexts
        .holdings
        .iter()
        .filter(|holding| holding.instrument_id == instrument_id)
        .map(|holding| {
            FormulaValueView::of_result(
                Some(holding.account_id),
                expression.evaluate(&holding.values),
            )
        })
        .collect()
}

/// The refusal of a name another formula in the portfolio already holds.
fn duplicate_name(error: sqlx::Error) -> ApiError {
    if saffron_db::is_unique_violation(&error) {
        ApiError::conflict(
            "duplicate_name",
            "another formula in this portfolio has that name",
        )
    } else {
        ApiError::from(error)
    }
}
