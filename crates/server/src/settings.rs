//! Installation settings that administrators change.

use axum::{Json, extract::State, http::StatusCode};
use saffron_db::{audit, settings};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{
    ai,
    auth::extract::AdminUser,
    error::{ApiError, ApiResult},
    notify::{self, NTFY_TOKEN, NTFY_TOPIC, NTFY_URL},
    request::JsonBody,
    state::AppState,
    users::record_audit,
};

/// Whether FT markets supplies fund prices when Yahoo has none. Off until an
/// administrator turns it on, because FT's terms of use are not yet reviewed.
pub const FT_FALLBACK: &str = "prices.ft_fallback";

/// Whether OP's public fund list is read for fund lookup and prices. On unless
/// an administrator turns it off.
pub const OP_FUNDS: &str = "prices.op_funds";

/// The settings as the API shows them.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each switch answers one independent question of the installation"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsView {
    /// See [`FT_FALLBACK`].
    pub ft_fallback: bool,
    /// See [`OP_FUNDS`].
    pub op_funds: bool,
    /// The alert push destination.
    pub ntfy: NtfyView,
    /// The news sources.
    pub news: NewsSourcesView,
    /// The LLM provider configuration.
    pub ai: ai::settings::AiView,
    /// Whether the daily digest job runs.
    pub digest_on: bool,
    /// Whether the daily discovery review runs.
    pub discovery_on: bool,
    /// Whether the weekly risk review runs.
    pub review_on: bool,
}

/// Whether each news source is fetched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsSourcesView {
    /// Company announcements from Nasdaq.
    pub nasdaq: bool,
    /// General news from Google News.
    pub google: bool,
}

/// The ntfy destination; the token itself is never returned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NtfyView {
    /// The server's base URL, empty when unset.
    pub url: String,
    /// The topic, empty when unset.
    pub topic: String,
    /// Whether a token is stored.
    pub token_set: bool,
    /// Whether alerts can be pushed at all.
    pub ready: bool,
}

/// Body of `PATCH /api/settings`; absent fields stay as they are, and an empty
/// string clears the field.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingsPatch {
    #[serde(default)]
    ft_fallback: Option<bool>,
    #[serde(default)]
    op_funds: Option<bool>,
    #[serde(default)]
    ntfy_url: Option<String>,
    #[serde(default)]
    ntfy_topic: Option<String>,
    #[serde(default)]
    ntfy_token: Option<String>,
    #[serde(default)]
    news_nasdaq: Option<bool>,
    #[serde(default)]
    news_google: Option<bool>,
    #[serde(default)]
    pub(crate) ai_provider: Option<String>,
    #[serde(default)]
    pub(crate) ai_anthropic_model: Option<String>,
    #[serde(default)]
    pub(crate) ai_anthropic_base: Option<String>,
    #[serde(default)]
    pub(crate) ai_anthropic_key: Option<String>,
    #[serde(default)]
    pub(crate) ai_openai_base: Option<String>,
    #[serde(default)]
    pub(crate) ai_openai_model: Option<String>,
    #[serde(default)]
    pub(crate) ai_openai_key: Option<String>,
    #[serde(default)]
    pub(crate) ai_opencode_base: Option<String>,
    #[serde(default)]
    pub(crate) ai_opencode_model: Option<String>,
    #[serde(default)]
    pub(crate) ai_opencode_key: Option<String>,
    #[serde(default)]
    pub(crate) ai_cap_eur: Option<String>,
    #[serde(default)]
    pub(crate) ai_prices: Option<String>,
    #[serde(default)]
    pub(crate) ai_reply_budget_digest: Option<String>,
    #[serde(default)]
    pub(crate) ai_reply_budget_call: Option<String>,
    #[serde(default)]
    pub(crate) ai_reply_budget_news: Option<String>,
    #[serde(default)]
    pub(crate) ai_reply_budget_ask: Option<String>,
    #[serde(default)]
    pub(crate) ai_reply_budget_discovery: Option<String>,
    #[serde(default)]
    pub(crate) ai_reply_budget_formula: Option<String>,
    #[serde(default)]
    pub(crate) ai_reply_budget_outlook: Option<String>,
    #[serde(default)]
    pub(crate) ai_reply_budget_scan: Option<String>,
    #[serde(default)]
    pub(crate) ai_reply_budget_review: Option<String>,
    #[serde(default)]
    pub(crate) ai_exa_key: Option<String>,
    #[serde(default)]
    pub(crate) ai_exa_base: Option<String>,
    #[serde(default)]
    pub(crate) ai_scheduled_search: Option<bool>,
    #[serde(default)]
    pub(crate) ai_search_price_eur: Option<String>,
    #[serde(default)]
    digest_on: Option<bool>,
    #[serde(default)]
    discovery_on: Option<bool>,
    #[serde(default)]
    review_on: Option<bool>,
}

/// Whether the FT fund fallback is on.
pub async fn ft_fallback(state: &AppState) -> ApiResult<bool> {
    flag(state, FT_FALLBACK).await
}

/// Whether OP fund data is on; unlike the other switches, it defaults to on.
pub async fn op_funds(state: &AppState) -> ApiResult<bool> {
    flag_or(state, OP_FUNDS, true).await
}

/// Stores one switch and audits it under `name`.
async fn store_flag(
    state: &AppState,
    user_id: i64,
    key: &str,
    name: &str,
    on: bool,
) -> ApiResult<()> {
    settings::set(&state.pool, key, if on { "on" } else { "off" }).await?;
    let detail = serde_json::json!({ (name): on }).to_string();
    record_audit(state, change_entry(user_id, key, &detail)).await;
    Ok(())
}

/// `GET /api/settings`
pub async fn show(State(state): State<AppState>, _: AdminUser) -> ApiResult<Json<SettingsView>> {
    Ok(Json(view(&state).await?))
}

/// `PATCH /api/settings`
pub async fn update(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    JsonBody(patch): JsonBody<SettingsPatch>,
) -> ApiResult<Json<SettingsView>> {
    // Every field is checked before anything is stored, so a refused field leaves
    // the saved settings exactly as they were.
    let changes = ai::settings::prepare(&state, &patch)?;
    let url = patch
        .ntfy_url
        .map(|text| check_url(text.trim()))
        .transpose()?;
    let topic = patch
        .ntfy_topic
        .map(|text| check_topic(text.trim()))
        .transpose()?;
    let token = match patch.ntfy_token {
        Some(text) if text.trim().is_empty() => Some(None),
        Some(text) => Some(Some(notify::seal_token(&state.secrets, text.trim())?)),
        None => None,
    };
    for (key, name, on) in [
        (crate::digest::ON, "digest_on", patch.digest_on),
        (crate::discovery::ON, "discovery_on", patch.discovery_on),
        (crate::review::ON, "review_on", patch.review_on),
        (FT_FALLBACK, "ft_fallback", patch.ft_fallback),
        (OP_FUNDS, "op_funds", patch.op_funds),
    ] {
        if let Some(on) = on {
            store_flag(&state, admin.user.id, key, name, on).await?;
        }
    }
    if let Some(url) = url {
        store(&state, NTFY_URL, &url, admin.user.id, "url").await?;
    }
    if let Some(topic) = topic {
        store(&state, NTFY_TOPIC, &topic, admin.user.id, "topic").await?;
    }
    if let Some(token) = token {
        match &token {
            Some(sealed) => settings::set(&state.pool, NTFY_TOKEN, sealed).await?,
            None => settings::remove(&state.pool, NTFY_TOKEN).await?,
        }
        let detail = serde_json::json!({ "token_set": token.is_some() }).to_string();
        record_audit(&state, change_entry(admin.user.id, NTFY_TOKEN, &detail)).await;
    }
    for (key, on) in [
        (crate::news::NASDAQ_ENABLED, patch.news_nasdaq),
        (crate::news::GOOGLE_ENABLED, patch.news_google),
    ] {
        if let Some(on) = on {
            settings::set(&state.pool, key, if on { "on" } else { "off" }).await?;
            let detail = serde_json::json!({ "enabled": on }).to_string();
            record_audit(&state, change_entry(admin.user.id, key, &detail)).await;
        }
    }
    ai::settings::apply(&state, admin.user.id, &changes).await?;
    Ok(Json(view(&state).await?))
}

/// `POST /api/settings/ntfy/test`: sends one test notification.
pub async fn ntfy_test(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
) -> ApiResult<StatusCode> {
    notify::send(
        &state,
        "Saffron test notification",
        "If you can read this, alert pushes reach your phone.",
    )
    .await?;
    let entry = audit::Entry {
        user_id: Some(admin.user.id),
        action: "settings.ntfy_test",
        target: None,
        detail: None,
    };
    record_audit(&state, entry).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn view(state: &AppState) -> ApiResult<SettingsView> {
    let url = text(state, NTFY_URL).await?;
    let topic = text(state, NTFY_TOPIC).await?;
    let token_set = settings::get(&state.pool, NTFY_TOKEN).await?.is_some();
    Ok(SettingsView {
        ft_fallback: ft_fallback(state).await?,
        op_funds: op_funds(state).await?,
        ntfy: NtfyView {
            ready: !url.is_empty() && !topic.is_empty(),
            url,
            topic,
            token_set,
        },
        news: NewsSourcesView {
            nasdaq: crate::news::enabled(state, crate::news::NASDAQ_ENABLED).await?,
            google: crate::news::enabled(state, crate::news::GOOGLE_ENABLED).await?,
        },
        ai: ai::settings::view(state).await?,
        digest_on: crate::digest::enabled(state).await?,
        discovery_on: crate::discovery::enabled(state).await?,
        review_on: crate::review::enabled(state).await?,
    })
}

/// Stores `value` under `key`, or removes the key when the value is empty, and
/// audits the change under `name`.
pub(crate) async fn store(
    state: &AppState,
    key: &str,
    value: &str,
    user_id: i64,
    name: &str,
) -> ApiResult<()> {
    if value.is_empty() {
        settings::remove(&state.pool, key).await?;
    } else {
        settings::set(&state.pool, key, value).await?;
    }
    let detail = serde_json::json!({ name: value }).to_string();
    record_audit(state, change_entry(user_id, key, &detail)).await;
    Ok(())
}

pub(crate) fn change_entry<'a>(user_id: i64, key: &'a str, detail: &'a str) -> audit::Entry<'a> {
    audit::Entry {
        user_id: Some(user_id),
        action: "settings.update",
        target: Some(key),
        detail: Some(detail),
    }
}

/// An http(s) URL with a host, or the empty string to clear it.
fn check_url(text: &str) -> ApiResult<String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    let parsed = Url::parse(text).map_err(|_| {
        ApiError::bad_request(
            "invalid_url",
            "the ntfy URL is not a URL, such as https://ntfy.sh",
        )
    })?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(ApiError::bad_request(
            "invalid_url",
            "the ntfy URL is an http or https address with a host",
        ));
    }
    Ok(parsed.to_string().trim_end_matches('/').to_owned())
}

/// A topic names alphanumerics, `-`, `_`, and `/` between subtopics; the empty
/// string clears it.
fn check_topic(text: &str) -> ApiResult<String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    let valid = text.split('/').all(|segment| {
        !segment.is_empty()
            && segment
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    });
    if !valid {
        return Err(ApiError::bad_request(
            "invalid_topic",
            "an ntfy topic uses letters, digits, `-`, and `_`, and `/` between subtopics",
        ));
    }
    Ok(text.to_owned())
}

/// The stored text of `key`, or the empty string.
pub(crate) async fn text(state: &AppState, key: &str) -> ApiResult<String> {
    Ok(settings::get(&state.pool, key).await?.unwrap_or_default())
}

async fn flag(state: &AppState, key: &str) -> ApiResult<bool> {
    flag_or(state, key, false).await
}

/// The stored switch, or `default` when no row exists.
async fn flag_or(state: &AppState, key: &str, default: bool) -> ApiResult<bool> {
    match settings::get(&state.pool, key).await?.as_deref() {
        None => Ok(default),
        Some("on") => Ok(true),
        Some("off") => Ok(false),
        Some(other) => Err(ApiError::internal(format!(
            "setting {key} holds {other:?}, not on or off"
        ))),
    }
}
