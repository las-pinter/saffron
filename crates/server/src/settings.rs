//! Installation settings that administrators change.

use std::str::FromStr;

use axum::{Json, extract::State, http::StatusCode};
use rust_decimal::Decimal;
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

/// The settings as the API shows them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsView {
    /// See [`FT_FALLBACK`].
    pub ft_fallback: bool,
    /// The alert push destination.
    pub ntfy: NtfyView,
    /// The news sources.
    pub news: NewsSourcesView,
    /// The LLM provider configuration.
    pub ai: AiView,
    /// Whether the daily digest job runs.
    pub digest_on: bool,
    /// Whether the daily discovery review runs.
    pub discovery_on: bool,
}

/// The LLM provider configuration; keys are never returned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiView {
    /// The chosen provider: `anthropic` or `openai`.
    pub provider: String,
    /// The Anthropic model id.
    pub anthropic_model: String,
    /// The Anthropic endpoint root, for a proxy or a private gateway.
    pub anthropic_base: String,
    /// Whether an Anthropic key is stored.
    pub anthropic_key_set: bool,
    /// The OpenAI-compatible endpoint root.
    pub openai_base: String,
    /// The OpenAI-compatible model id.
    pub openai_model: String,
    /// Whether an OpenAI-compatible key is stored.
    pub openai_key_set: bool,
    /// The monthly budget in EUR.
    pub cap_eur: String,
    /// Price overrides as JSON.
    pub prices: String,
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
    ai_provider: Option<String>,
    #[serde(default)]
    ai_anthropic_model: Option<String>,
    #[serde(default)]
    ai_anthropic_base: Option<String>,
    #[serde(default)]
    ai_anthropic_key: Option<String>,
    #[serde(default)]
    ai_openai_base: Option<String>,
    #[serde(default)]
    ai_openai_model: Option<String>,
    #[serde(default)]
    ai_openai_key: Option<String>,
    #[serde(default)]
    ai_cap_eur: Option<String>,
    #[serde(default)]
    ai_prices: Option<String>,
    #[serde(default)]
    digest_on: Option<bool>,
    #[serde(default)]
    discovery_on: Option<bool>,
}

/// Whether the FT fund fallback is on.
pub async fn ft_fallback(state: &AppState) -> ApiResult<bool> {
    flag(state, FT_FALLBACK).await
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
    let ai_provider = patch
        .ai_provider
        .map(|text| check_provider(text.trim()))
        .transpose()?;
    let ai_anthropic_model = patch.ai_anthropic_model.map(|text| text.trim().to_owned());
    let ai_anthropic_base = patch
        .ai_anthropic_base
        .map(|text| check_ai_url(text.trim()))
        .transpose()?;
    let ai_anthropic_key = seal_field(&state, patch.ai_anthropic_key, ai::ANTHROPIC_KEY_PURPOSE)?;
    let ai_openai_base = patch
        .ai_openai_base
        .map(|text| check_ai_url(text.trim()))
        .transpose()?;
    let ai_openai_model = patch.ai_openai_model.map(|text| text.trim().to_owned());
    let ai_openai_key = seal_field(&state, patch.ai_openai_key, ai::OPENAI_KEY_PURPOSE)?;
    let ai_cap = patch
        .ai_cap_eur
        .map(|text| check_cap(text.trim()))
        .transpose()?;
    let ai_prices = patch
        .ai_prices
        .map(|text| check_prices(text.trim()))
        .transpose()?;
    for (key, on, name) in [
        (crate::digest::ON, patch.digest_on, "digest_on"),
        (crate::discovery::ON, patch.discovery_on, "discovery_on"),
    ] {
        if let Some(on) = on {
            settings::set(&state.pool, key, if on { "on" } else { "off" }).await?;
            let detail = serde_json::json!({ (name): on }).to_string();
            record_audit(&state, change_entry(admin.user.id, key, &detail)).await;
        }
    }
    if let Some(on) = patch.ft_fallback {
        settings::set(&state.pool, FT_FALLBACK, if on { "on" } else { "off" }).await?;
        let detail = serde_json::json!({ "ft_fallback": on }).to_string();
        record_audit(&state, change_entry(admin.user.id, FT_FALLBACK, &detail)).await;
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
    let changes = AiChanges {
        provider: ai_provider,
        anthropic_model: ai_anthropic_model,
        anthropic_base: ai_anthropic_base,
        anthropic_key: ai_anthropic_key,
        openai_base: ai_openai_base,
        openai_model: ai_openai_model,
        openai_key: ai_openai_key,
        cap: ai_cap,
        prices: ai_prices,
    };
    apply_ai(&state, admin.user.id, &changes).await?;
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
        ai: AiView {
            provider: ai::text_or(state, ai::PROVIDER, ai::DEFAULT_PROVIDER).await?,
            anthropic_model: ai::text_or(state, ai::ANTHROPIC_MODEL, ai::DEFAULT_ANTHROPIC_MODEL)
                .await?,
            anthropic_key_set: settings::get(&state.pool, ai::ANTHROPIC_KEY)
                .await?
                .is_some(),
            anthropic_base: ai::text_or(state, ai::ANTHROPIC_BASE_SETTING, ai::ANTHROPIC_BASE)
                .await?,
            openai_base: ai::text_or(state, ai::OPENAI_BASE, ai::DEFAULT_OPENAI_BASE).await?,
            openai_model: ai::text_or(state, ai::OPENAI_MODEL, "").await?,
            openai_key_set: settings::get(&state.pool, ai::OPENAI_KEY).await?.is_some(),
            cap_eur: ai::text_or(state, ai::CAP_EUR, ai::DEFAULT_CAP_EUR).await?,
            prices: crate::settings::text(state, ai::PRICES).await?,
        },
        digest_on: crate::digest::enabled(state).await?,
        discovery_on: crate::discovery::enabled(state).await?,
    })
}

/// What a patch does to a sealed key field.
enum KeyChange {
    /// The field was absent; the stored key stays.
    Keep,
    /// The field was empty; the stored key goes.
    Clear,
    /// The field carried a key; it is sealed and stored.
    Store(String),
}

/// One patch's AI changes, validated.
struct AiChanges {
    provider: Option<String>,
    anthropic_model: Option<String>,
    anthropic_base: Option<String>,
    anthropic_key: KeyChange,
    openai_base: Option<String>,
    openai_model: Option<String>,
    openai_key: KeyChange,
    cap: Option<Decimal>,
    prices: Option<String>,
}

/// Stores the validated AI changes and audits each one.
async fn apply_ai(state: &AppState, user_id: i64, changes: &AiChanges) -> ApiResult<()> {
    if let Some(provider) = &changes.provider {
        store(state, ai::PROVIDER, provider, user_id, "provider").await?;
    }
    if let Some(model) = &changes.anthropic_model {
        store(state, ai::ANTHROPIC_MODEL, model, user_id, "model").await?;
    }
    if let Some(base) = &changes.anthropic_base {
        store(state, ai::ANTHROPIC_BASE_SETTING, base, user_id, "base").await?;
    }
    if let Some(base) = &changes.openai_base {
        store(state, ai::OPENAI_BASE, base, user_id, "base").await?;
    }
    if let Some(model) = &changes.openai_model {
        store(state, ai::OPENAI_MODEL, model, user_id, "model").await?;
    }
    if let Some(cap) = changes.cap {
        store(state, ai::CAP_EUR, &cap.to_string(), user_id, "cap_eur").await?;
    }
    if let Some(prices) = &changes.prices {
        store(state, ai::PRICES, prices, user_id, "prices").await?;
    }
    for (key, change) in [
        (ai::ANTHROPIC_KEY, &changes.anthropic_key),
        (ai::OPENAI_KEY, &changes.openai_key),
    ] {
        let set = match change {
            KeyChange::Keep => continue,
            KeyChange::Clear => {
                settings::remove(&state.pool, key).await?;
                false
            }
            KeyChange::Store(sealed) => {
                settings::set(&state.pool, key, sealed).await?;
                true
            }
        };
        let detail = serde_json::json!({ "key_set": set }).to_string();
        record_audit(state, change_entry(user_id, key, &detail)).await;
    }
    Ok(())
}

/// Seals a key field: absent keeps the stored key, empty clears it.
fn seal_field(state: &AppState, text: Option<String>, purpose: &str) -> ApiResult<KeyChange> {
    match text {
        Some(text) if text.trim().is_empty() => Ok(KeyChange::Clear),
        Some(text) => Ok(KeyChange::Store(
            state
                .secrets
                .seal(text.trim().as_bytes(), purpose)
                .map_err(ApiError::internal)?,
        )),
        None => Ok(KeyChange::Keep),
    }
}

/// A provider name Saffron knows.
fn check_provider(text: &str) -> ApiResult<String> {
    if ai::known_provider(text) {
        return Ok(text.to_owned());
    }
    Err(ApiError::bad_request(
        "invalid_provider",
        "the AI provider is `anthropic` or `openai`",
    ))
}

/// An http(s) URL with a host, or the empty string to use the default.
fn check_ai_url(text: &str) -> ApiResult<String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    let parsed = Url::parse(text).map_err(|_| {
        ApiError::bad_request("invalid_url", "the AI endpoint is not an http(s) URL")
    })?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(ApiError::bad_request(
            "invalid_url",
            "the AI endpoint is an http or https address with a host",
        ));
    }
    Ok(parsed.to_string().trim_end_matches('/').to_owned())
}

/// A monthly cap: a non-negative decimal in EUR.
fn check_cap(text: &str) -> ApiResult<Decimal> {
    Decimal::from_str(text)
        .ok()
        .filter(|cap| !cap.is_sign_negative())
        .ok_or_else(|| {
            ApiError::bad_request(
                "invalid_cap",
                "the monthly AI cap is a non-negative amount in EUR",
            )
        })
}

/// The price overrides as the pricing module reads them.
fn check_prices(text: &str) -> ApiResult<String> {
    saffron_ai::pricing::overrides(text)
        .map_err(|error| ApiError::bad_request("invalid_prices", error.to_string()))?;
    Ok(text.to_owned())
}

/// Stores `value` under `key`, or removes the key when the value is empty, and
/// audits the change under `name`.
async fn store(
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

fn change_entry<'a>(user_id: i64, key: &'a str, detail: &'a str) -> audit::Entry<'a> {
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
    match settings::get(&state.pool, key).await?.as_deref() {
        None | Some("off") => Ok(false),
        Some("on") => Ok(true),
        Some(other) => Err(ApiError::internal(format!(
            "setting {key} holds {other:?}, not on or off"
        ))),
    }
}
