//! LLM calls: the configured provider, the monthly cap, and the privacy mode.
//!
//! An administrator configures Anthropic, an OpenAI-compatible endpoint, or
//! `OpenCode` Go, with one default; every call is logged with its tokens and
//! EUR cost, and the monthly cap refuses calls once it is spent. A user may
//! switch privacy mode on, which keeps EUR amounts out of that user's prompts.

mod agent;
mod budget;
mod call;
pub mod endpoint;
pub mod settings;

pub use agent::{Loop, closing_system, converse, run_tool, scheduled_search, search_tools};
pub(crate) use budget::parse_reply_budget;
pub use budget::{
    Job, MAX_REPLY_TOKENS, REPLY_BUDGET_ASK, REPLY_BUDGET_CALL, REPLY_BUDGET_DIGEST,
    REPLY_BUDGET_DISCOVERY, REPLY_BUDGET_FORMULA, REPLY_BUDGET_NEWS, REPLY_BUDGET_OUTLOOK,
    REPLY_BUDGET_REVIEW, REPLY_BUDGET_SCAN, reply_budget,
};
pub use call::{Call, check_search_cap, complete, log_search, note_unreadable};
pub use saffron_ai::prompt::HoldingLine;

use std::{collections::BTreeMap, str::FromStr};

use axum::{
    Json, Router,
    extract::State,
    routing::{get, patch},
};
use jiff::Timestamp;
use rust_decimal::Decimal;
use saffron_ai::{Config, Kind, pricing::Price};
use saffron_db::{ai_calls, audit, settings as stored, time, user_settings};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{
    auth::extract::CurrentUser,
    error::{ApiError, ApiResult},
    request::{JsonBody, QueryParam},
    state::AppState,
    users::record_audit,
};

/// The chosen provider: `anthropic`, `openai`, or `opencode-go`.
pub const PROVIDER: &str = "ai.provider";
/// The Anthropic model id.
pub const ANTHROPIC_MODEL: &str = "ai.anthropic_model";
/// The sealed Anthropic API key.
pub const ANTHROPIC_KEY: &str = "ai.anthropic_key";
/// The OpenAI-compatible endpoint root.
pub const OPENAI_BASE: &str = "ai.openai_base";
/// The OpenAI-compatible model id.
pub const OPENAI_MODEL: &str = "ai.openai_model";
/// The sealed OpenAI-compatible API key; a local Ollama needs none.
pub const OPENAI_KEY: &str = "ai.openai_key";
/// The `OpenCode` Go endpoint root.
pub const OPENCODE_BASE: &str = "ai.opencode_base";
/// The `OpenCode` Go model id.
pub const OPENCODE_MODEL: &str = "ai.opencode_model";
/// The sealed `OpenCode` Go API key.
pub const OPENCODE_KEY: &str = "ai.opencode_key";
/// The monthly budget in EUR.
pub const CAP_EUR: &str = "ai.cap_eur";
/// Price overrides as JSON, in EUR per million tokens.
pub const PRICES: &str = "ai.prices";
/// The per-user privacy mode.
pub const PRIVACY: &str = "ai.privacy";
/// The per-user switch that lets the ask box use the provider's web search.
pub const WEB_SEARCH: &str = "ai.web_search";

/// The provider used until an administrator chooses another.
pub const DEFAULT_PROVIDER: &str = "anthropic";
/// The Anthropic model used until an administrator chooses another.
pub const DEFAULT_ANTHROPIC_MODEL: &str = "claude-sonnet-5-5";
/// The monthly budget used until an administrator chooses another.
pub const DEFAULT_CAP_EUR: &str = "10";
/// The Anthropic endpoint root, replaced through Settings for a proxy.
pub const ANTHROPIC_BASE: &str = "https://api.anthropic.com";
/// The setting that replaces the Anthropic endpoint root.
pub const ANTHROPIC_BASE_SETTING: &str = "ai.anthropic_base";
/// The `OpenAI` endpoint root, replaced for Ollama.
pub const DEFAULT_OPENAI_BASE: &str = "https://api.openai.com/v1";
/// The `OpenCode` Go endpoint root.
pub const DEFAULT_OPENCODE_BASE: &str = "https://opencode.ai/inference/go/openai/v1";
/// The sealing purpose of the Anthropic key.
pub const ANTHROPIC_KEY_PURPOSE: &str = "ai.anthropic_key";
/// The sealing purpose of the OpenAI-compatible key.
pub const OPENAI_KEY_PURPOSE: &str = "ai.openai_key";
/// The sealing purpose of the `OpenCode` Go key.
pub const OPENCODE_KEY_PURPOSE: &str = "ai.opencode_key";
/// How long a call is kept in the log.
pub const KEEP_DAYS: i64 = 365;
/// How many calls a read returns without a limit.
const DEFAULT_LIMIT: i64 = 50;
/// The largest read the call log answers.
const MAX_LIMIT: i64 = 200;

/// The configured provider, or `None` until one is set up (Anthropic and
/// `OpenCode` Go need a key; `OpenCode` Go and an OpenAI-compatible endpoint
/// need a model id).
pub async fn config(state: &AppState) -> ApiResult<Option<Config>> {
    let kind = Kind::parse(&text_or(state, PROVIDER, DEFAULT_PROVIDER).await?)
        .ok_or_else(|| ApiError::internal("the stored AI provider is unknown"))?;
    let config = match kind {
        Kind::Anthropic => {
            let Some(key) = open_key(state, ANTHROPIC_KEY, ANTHROPIC_KEY_PURPOSE).await? else {
                return Ok(None);
            };
            Config {
                kind,
                // Checked on every read: a base stored by an older build must
                // not keep sending the key over plain http.
                base: endpoint::url(
                    &text_or(state, ANTHROPIC_BASE_SETTING, ANTHROPIC_BASE).await?,
                )?,
                model: text_or(state, ANTHROPIC_MODEL, DEFAULT_ANTHROPIC_MODEL).await?,
                key: Some(key),
            }
        }
        Kind::OpenAiCompatible => {
            let model = text_or(state, OPENAI_MODEL, "").await?;
            if model.is_empty() {
                return Ok(None);
            }
            Config {
                kind,
                base: openai_endpoint(state).await?,
                model,
                key: open_key(state, OPENAI_KEY, OPENAI_KEY_PURPOSE).await?,
            }
        }
        Kind::OpenCodeGo => {
            let Some(key) = open_key(state, OPENCODE_KEY, OPENCODE_KEY_PURPOSE).await? else {
                return Ok(None);
            };
            let model = text_or(state, OPENCODE_MODEL, "").await?;
            if model.is_empty() {
                return Ok(None);
            }
            Config {
                kind,
                base: endpoint::url(&text_or(state, OPENCODE_BASE, DEFAULT_OPENCODE_BASE).await?)?,
                model,
                key: Some(key),
            }
        }
    };
    Ok(Some(config))
}

/// The monthly budget in EUR.
pub async fn cap(state: &AppState) -> ApiResult<Decimal> {
    let text = text_or(state, CAP_EUR, DEFAULT_CAP_EUR).await?;
    Decimal::from_str(text.trim())
        .ok()
        .filter(|cap| !cap.is_sign_negative())
        .ok_or_else(|| ApiError::internal(format!("the AI cap is not a number: {text:?}")))
}

/// What this month's calls have cost so far, in EUR.
pub async fn spent(state: &AppState, now: Timestamp) -> ApiResult<Decimal> {
    let start = month_start(state, now)?;
    Ok(ai_calls::spent_since(&state.pool, &time::to_text(start)).await?)
}

/// The price overrides an administrator stored.
pub async fn price_overrides(state: &AppState) -> ApiResult<BTreeMap<String, Price>> {
    let json = crate::settings::text(state, PRICES).await?;
    saffron_ai::pricing::overrides(&json).map_err(|error| ApiError::internal(error.to_string()))
}

/// Whether `user_id` keeps EUR amounts out of their prompts.
pub async fn privacy(state: &AppState, user_id: i64) -> ApiResult<bool> {
    Ok(user_settings::get(&state.pool, user_id, PRIVACY)
        .await?
        .as_deref()
        == Some("on"))
}

/// Whether `config` offers the web-search tool. Only the wire format decides:
/// Anthropic takes the tool and answers whether the chosen model accepts it, so
/// a new model or a proxy alias needs no code change here. A model that refuses
/// it answers `search_unavailable` when a question asks for a search.
#[must_use]
pub fn search_capable(config: &Config) -> bool {
    config.kind.supports_web_search()
}

/// Whether `user_id` allows the provider's web search in the ask box.
pub async fn web_search(state: &AppState, user_id: i64) -> ApiResult<bool> {
    Ok(user_settings::get(&state.pool, user_id, WEB_SEARCH)
        .await?
        .as_deref()
        == Some("on"))
}

/// The holdings block of a prompt, in `user_id`'s privacy form.
pub async fn portfolio_context(
    state: &AppState,
    user_id: Option<i64>,
    lines: &[HoldingLine],
    currency: &str,
) -> ApiResult<String> {
    // A scheduled job has no user to keep a setting for, so it keeps the real
    // amounts, like the digest does.
    let privacy = match user_id {
        Some(user_id) => privacy(state, user_id).await?,
        None => false,
    };
    Ok(saffron_ai::prompt::portfolio_summary(
        lines, privacy, currency,
    ))
}

/// The local day the call log was last pruned.
pub const PRUNED_ON: &str = "ai.pruned_on";
/// How often the prune check runs.
const PRUNE_TICK: std::time::Duration = std::time::Duration::from_hours(1);

/// Deletes calls older than [`KEEP_DAYS`], once per local day.
pub async fn prune(state: &AppState, now: Timestamp) -> ApiResult<u64> {
    let day = now
        .to_zoned_datetime(state.timezone.clone())
        .date()
        .to_string();
    if stored::get(&state.pool, PRUNED_ON).await?.as_deref() == Some(day.as_str()) {
        return Ok(0);
    }
    let before = time::to_text(now - jiff::SignedDuration::from_hours(KEEP_DAYS * 24));
    let gone = ai_calls::prune(&state.pool, &before).await?;
    stored::set(&state.pool, PRUNED_ON, &day).await?;
    Ok(gone)
}

/// Starts the call-log prune loop.
pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(PRUNE_TICK);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            match prune(&state, state.clock.now()).await {
                Ok(gone) if gone > 0 => tracing::info!(gone, "old AI calls pruned"),
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "the AI call prune failed"),
            }
        }
    });
}

/// The first day of the month `now` falls in, in the installation's zone.
fn month_start(state: &AppState, now: Timestamp) -> ApiResult<Timestamp> {
    month_start_in(&state.timezone, now)
}

/// The first instant of `now`'s month in `zone`, which is the installation's.
fn month_start_in(zone: &jiff::tz::TimeZone, now: Timestamp) -> ApiResult<Timestamp> {
    let first = now
        .to_zoned_datetime(zone.clone())
        .date()
        .with()
        .day(1)
        .build()
        .map_err(|error| ApiError::internal(format!("cannot find the month start: {error}")))?;
    zone.to_timestamp(first.at(0, 0, 0, 0))
        .map_err(|error| ApiError::internal(format!("cannot place the month start: {error}")))
}

/// The routes about AI, mounted at the API root.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/ai/status", get(status))
        .route("/ai/privacy", patch(set_privacy))
        .route("/ai/web_search", patch(set_web_search))
        .route("/ai/calls", get(calls))
}

/// This month's spend and the caller's privacy mode.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag answers one independent question the desk and the box ask"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusView {
    /// Whether a provider is ready to answer.
    pub configured: bool,
    /// The chosen provider.
    pub provider: String,
    /// The model the chosen provider would use.
    pub model: String,
    /// The monthly budget in EUR.
    pub cap_eur: Decimal,
    /// What this month's calls have cost.
    pub spent_eur: Decimal,
    /// Whether the caller keeps EUR amounts out of prompts.
    pub privacy: bool,
    /// Whether the caller allows the provider's web search in the ask box.
    pub web_search: bool,
    /// Whether any search route exists: the provider's own tool or an Exa key.
    pub web_search_available: bool,
    /// Why the stored endpoint cannot be used, when it cannot: `insecure_url`
    /// or `invalid_url`. Reported here rather than as a refusal, because the
    /// settings form that repairs the endpoint reads this view.
    pub endpoint_error: Option<String>,
}

/// `GET /api/ai/status`
pub async fn status(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
) -> ApiResult<Json<StatusView>> {
    let now = state.clock.now();
    let mut endpoint_error = None;
    let configured = match config(&state).await {
        Ok(config) => config,
        Err(error) if is_endpoint_error(&error) => {
            endpoint_error = Some(error.code().to_owned());
            None
        }
        Err(error) => return Err(error),
    };
    let provider = text_or(&state, PROVIDER, DEFAULT_PROVIDER).await?;
    let model = match &configured {
        Some(config) => config.model.clone(),
        None => match Kind::parse(&provider) {
            Some(Kind::OpenAiCompatible) => text_or(&state, OPENAI_MODEL, "").await?,
            Some(Kind::OpenCodeGo) => text_or(&state, OPENCODE_MODEL, "").await?,
            _ => text_or(&state, ANTHROPIC_MODEL, DEFAULT_ANTHROPIC_MODEL).await?,
        },
    };
    Ok(Json(StatusView {
        configured: configured.is_some(),
        provider,
        model,
        cap_eur: cap(&state).await?,
        spent_eur: spent(&state, now).await?,
        privacy: privacy(&state, session.user.id).await?,
        web_search: web_search(&state, session.user.id).await?,
        // The provider's own search, or Exa through the tool loop.
        web_search_available: crate::search::settings::key(&state).await?.is_some()
            || configured.as_ref().is_some_and(search_capable),
        endpoint_error,
    }))
}

/// Whether `error` is the stored endpoint refusing to be used. The ask box and
/// the jobs keep it an error; the status view reports it so it can be repaired.
fn is_endpoint_error(error: &ApiError) -> bool {
    matches!(error.code(), "insecure_url" | "invalid_url")
}

/// Body of `PATCH /api/ai/privacy`, and its answer.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrivacyPatch {
    enabled: bool,
}

/// `PATCH /api/ai/privacy`: the caller's own privacy mode.
pub async fn set_privacy(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    JsonBody(patch): JsonBody<PrivacyPatch>,
) -> ApiResult<Json<PrivacyPatch>> {
    if patch.enabled {
        user_settings::set(&state.pool, session.user.id, PRIVACY, "on").await?;
    } else {
        user_settings::remove(&state.pool, session.user.id, PRIVACY).await?;
    }
    let detail = serde_json::json!({ "enabled": patch.enabled }).to_string();
    let entry = audit::Entry {
        user_id: Some(session.user.id),
        action: "ai.privacy",
        target: None,
        detail: Some(&detail),
    };
    record_audit(&state, entry).await;
    Ok(Json(PrivacyPatch {
        enabled: patch.enabled,
    }))
}

/// Body of `PATCH /api/ai/web_search`, and its answer.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WebSearchPatch {
    enabled: bool,
}

/// `PATCH /api/ai/web_search`: the caller's own web search switch.
pub async fn set_web_search(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    JsonBody(patch): JsonBody<WebSearchPatch>,
) -> ApiResult<Json<WebSearchPatch>> {
    if patch.enabled {
        user_settings::set(&state.pool, session.user.id, WEB_SEARCH, "on").await?;
    } else {
        user_settings::remove(&state.pool, session.user.id, WEB_SEARCH).await?;
    }
    let detail = serde_json::json!({ "enabled": patch.enabled }).to_string();
    let entry = audit::Entry {
        user_id: Some(session.user.id),
        action: "ai.web_search",
        target: None,
        detail: Some(&detail),
    };
    record_audit(&state, entry).await;
    Ok(Json(WebSearchPatch {
        enabled: patch.enabled,
    }))
}

/// One query for the call log.
#[derive(Debug, Deserialize)]
pub struct CallsQuery {
    #[serde(default)]
    limit: Option<i64>,
    /// An administrator's installation-wide view.
    #[serde(default)]
    all: Option<bool>,
}

/// `GET /api/ai/calls`: the caller's newest calls.
pub async fn calls(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    QueryParam(query): QueryParam<CallsQuery>,
) -> ApiResult<Json<Vec<CallView>>> {
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let calls = if query.all == Some(true) && session.user.is_admin {
        ai_calls::recent_all(&state.pool, limit).await?
    } else {
        ai_calls::recent(&state.pool, session.user.id, limit).await?
    };
    Ok(Json(calls.into_iter().map(CallView::from).collect()))
}

/// One call as the API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallView {
    /// Its row id.
    pub id: i64,
    /// When the call was made.
    pub at: String,
    /// Who asked; `None` for a scheduled job.
    pub user_id: Option<i64>,
    /// The provider name.
    pub provider: String,
    /// The model id.
    pub model: String,
    /// What the call was for.
    pub purpose: String,
    /// The input tokens.
    pub input_tokens: i64,
    /// The output tokens.
    pub output_tokens: i64,
    /// The EUR cost.
    pub cost_eur: Decimal,
    /// How long the call took.
    pub duration_ms: i64,
    /// How it ended: `ok`, `error`, or `refused`.
    pub status: String,
    /// The error code of a failed call.
    pub error_code: Option<String>,
    /// Whether the model had a price; an unpriced call costs nothing.
    pub price_known: bool,
}

impl From<ai_calls::Call> for CallView {
    fn from(call: ai_calls::Call) -> Self {
        Self {
            id: call.id,
            at: call.at,
            user_id: call.user_id,
            provider: call.provider,
            model: call.model,
            purpose: call.purpose,
            input_tokens: call.input_tokens,
            output_tokens: call.output_tokens,
            cost_eur: call.cost_eur,
            duration_ms: call.duration_ms,
            status: call.status,
            error_code: call.error_code,
            price_known: call.price_known,
        }
    }
}

/// The stored text of `key`, or `fallback`.
pub(crate) async fn text_or(state: &AppState, key: &str, fallback: &str) -> ApiResult<String> {
    Ok(stored::get(&state.pool, key)
        .await?
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| fallback.to_owned()))
}

/// The sealed key stored under `key`, opened.
pub(crate) async fn open_key(
    state: &AppState,
    key: &str,
    purpose: &str,
) -> ApiResult<Option<String>> {
    let Some(sealed) = stored::get(&state.pool, key).await? else {
        return Ok(None);
    };
    let opened = state
        .secrets
        .open(&sealed, purpose)
        .map_err(ApiError::internal)?;
    let text = String::from_utf8(opened)
        .map_err(|_| ApiError::internal("the stored AI key is not text"))?;
    Ok(Some(text))
}

/// The stored OpenAI-compatible endpoint root, or the default.
async fn openai_endpoint(state: &AppState) -> ApiResult<Url> {
    endpoint::url(&text_or(state, OPENAI_BASE, DEFAULT_OPENAI_BASE).await?)
}

/// Whether `key` names a provider.
#[must_use]
pub fn known_provider(key: &str) -> bool {
    Kind::parse(key).is_some()
}

#[cfg(test)]
mod tests {
    use jiff::tz::TimeZone;

    use super::*;

    #[test]
    fn the_month_starts_in_the_installation_zone() {
        let zone = TimeZone::get("Europe/Helsinki").expect("a zone");
        // 2026-11-30T23:30Z is 01:30 on 1 December in Helsinki but still
        // November in UTC: the local month began at 2026-11-30T22:00Z, and a
        // boundary read in UTC would answer a month earlier.
        let now: Timestamp = "2026-11-30T23:30:00Z".parse().expect("timestamp");

        let start = month_start_in(&zone, now).expect("the start");
        let expected: Timestamp = "2026-11-30T22:00:00Z".parse().expect("timestamp");
        assert_eq!(start, expected);
    }
}
