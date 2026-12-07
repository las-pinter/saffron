//! The AI suggestion: a schema-only prompt, and one checked expression back.
//!
//! The prompt carries the language reference, the chosen scope's field and
//! function names, and the user's own words. It carries no portfolio amounts or
//! holdings; the model only authors an expression for the user to save.

use axum::{Json, extract::State, http::StatusCode};
use saffron_ai::{ChatRequest, Message};
use saffron_core::{
    formula::{Formula, fields, function_signatures},
    performance::{ASSET_CLASSES, REGIONS},
};
use serde::{Deserialize, Serialize};

use super::model::{FormulaFormat, FormulaScope};
use crate::{
    ai::{Call, Job, complete, reply_budget},
    auth::extract::CurrentUser,
    error::{ApiError, ApiResult},
    request::JsonBody,
    state::AppState,
};

/// The longest request text sent to the provider.
pub const MAX_REQUEST_CHARS: usize = 2_000;
/// The AI call's purpose, as its log row records it.
pub const PURPOSE: &str = "formula";

/// Body of `POST /api/portfolios/{portfolio_id}/formulas/suggest`.
#[derive(Debug, Deserialize)]
pub struct SuggestRequest {
    /// What the user wants the formula to compute or watch.
    pub request: String,
    /// What the formula reads.
    pub scope: FormulaScope,
    /// How a metric shows the result.
    #[serde(default)]
    pub format: FormulaFormat,
}

/// A suggestion as the API answers it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestionView {
    /// A checked expression for the chosen scope.
    pub expression: String,
    /// What it computes, in plain words.
    pub explanation: String,
    /// A currency or data assumption the user should know about.
    pub assumptions: String,
}

/// `POST /api/portfolios/{portfolio_id}/formulas/suggest`
pub async fn suggest(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    JsonBody(request): JsonBody<SuggestRequest>,
) -> ApiResult<Json<SuggestionView>> {
    let want = request.request.trim();
    if want.is_empty() || want.chars().count() > MAX_REQUEST_CHARS {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!("a suggestion request is 1 to {MAX_REQUEST_CHARS} characters"),
        ));
    }
    let budget = reply_budget(&state, Job::Formula).await?;
    let reply = complete(
        &state,
        Call {
            user_id: Some(session.user.id),
            purpose: PURPOSE,
            request: ChatRequest {
                system: Some(prompt(request.scope, request.format)),
                session: None,
                messages: vec![Message::user(want)],
                tools: Vec::new(),
                max_tokens: budget,
                web_search: false,
            },
        },
    )
    .await?;
    let suggestion = parse(&reply.text)?;
    Formula::parse(request.scope.engine(), &suggestion.expression).map_err(|error| {
        ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            error.code(),
            error.to_string(),
        )
    })?;
    Ok(Json(suggestion))
}

/// The schema-only instructions for one scope and format.
fn prompt(scope: FormulaScope, format: FormulaFormat) -> String {
    let engine = scope.engine();
    let field_list = fields(engine).join("\n- ");
    let function_list = function_signatures(engine).join("\n- ");
    let asset_classes = ASSET_CLASSES.join(", ");
    let regions = REGIONS.join(", ");
    format!(
        "You write one formula in Saffron's safe expression language for the \
{scope} scope. The expression will show as a {format} metric and/or alert \
when it is true.

The language:
- types are numbers, booleans, and text; no dates, arrays, nulls, or variables.
- boolean literals are true and false.
- operators, lowest to highest precedence: or; and; ==, !=, <, <=, >, >=; +, -; \
*, /, %; unary - and not; parentheses.
- text literals use double quotes.
- if(condition, then, else) picks one branch lazily; both branches have the \
same type.
- round(number, places) needs places as an integer literal from 0 to 8.
- percent fields are 0 to 100.
- monetary fields carry their unit in the suffix: _base is the portfolio's base \
currency, _account the account's, _instrument the instrument's.
- an alert needs an expression that evaluates to true or false; a metric should \
evaluate to a number.
- an unavailable value (a missing price or rate, for example) skips the whole \
formula; it is never treated as zero.

Functions:
- {function_list}

Fields of the {scope} scope:
- {field_list}

The asset-class keys are {asset_classes}; the region keys are {regions}. The \
portfolio weight functions match these keys exactly and give zero for an \
unknown key; a drift function is unavailable when the key has no target. Keep \
the expression under {MAX_CHARS} characters.

Answer with exactly one JSON object and nothing else:
{{\"expression\": \"<the formula>\", \"explanation\": \"<what it computes, in plain words>\", \"assumptions\": \"<any currency or data assumption>\"}}",
        scope = scope.as_str(),
        format = format.as_str(),
        MAX_CHARS = saffron_core::formula::MAX_CHARS,
    )
}

/// Reads the suggestion object out of an answer, tolerating text around it.
fn parse(text: &str) -> ApiResult<SuggestionView> {
    let Some(start) = text.find('{') else {
        return Err(unreadable());
    };
    let mut values =
        serde_json::Deserializer::from_str(&text[start..]).into_iter::<RawSuggestion>();
    let raw = values
        .next()
        .ok_or_else(unreadable)?
        .map_err(|_| unreadable())?;
    let expression = raw.expression.trim();
    if expression.is_empty() {
        return Err(unreadable());
    }
    Ok(SuggestionView {
        expression: expression.to_owned(),
        explanation: raw.explanation.trim().to_owned(),
        assumptions: raw.assumptions.trim().to_owned(),
    })
}

#[derive(Debug, Deserialize)]
struct RawSuggestion {
    expression: String,
    #[serde(default)]
    explanation: String,
    #[serde(default)]
    assumptions: String,
}

/// The refusal of an answer with no usable object in it.
fn unreadable() -> ApiError {
    ApiError::new(
        StatusCode::BAD_GATEWAY,
        "ai_invalid_reply",
        "the AI answered without a usable suggestion",
    )
}
