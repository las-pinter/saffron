//! The AI settings: the view an administrator reads, and the changes a patch
//! stores. Every field is checked before anything is written, so a refused
//! field leaves the saved settings exactly as they were.

use rust_decimal::Decimal;
use saffron_db::settings;
use serde::{Deserialize, Serialize};
use std::str::FromStr;

use crate::{
    error::{ApiError, ApiResult},
    settings::{SettingsPatch, change_entry, store},
    state::AppState,
    users::record_audit,
};

use super as ai;

/// The LLM provider configuration; keys are never returned.
// A flat mirror of the settings form, one field per control.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiView {
    /// The chosen provider: `anthropic`, `openai`, or `opencode-go`.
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
    /// The `OpenCode` Go endpoint root.
    pub opencode_base: String,
    /// The `OpenCode` Go model id.
    pub opencode_model: String,
    /// Whether an `OpenCode` Go key is stored.
    pub opencode_key_set: bool,
    /// Whether an Exa search key is stored.
    pub exa_key_set: bool,
    /// The Exa endpoint root.
    pub exa_base: String,
    /// Whether the scheduled AI jobs may search.
    pub scheduled_search: bool,
    /// The price of one search in EUR.
    pub search_price_eur: String,
    /// The built-in search price, shown as the form's hint.
    pub search_price_default: String,
    /// The largest search price the server accepts, in EUR.
    pub search_price_max: String,
    /// The monthly budget in EUR.
    pub cap_eur: String,
    /// Price overrides as JSON.
    pub prices: String,
    /// The stored reply budget of the daily brief; empty means the default.
    pub reply_budget_digest: String,
    /// The stored reply budget of an instrument call; empty means the default.
    pub reply_budget_call: String,
    /// The stored reply budget of one news reading; empty means the default.
    pub reply_budget_news: String,
    /// The stored reply budget of the ask box; empty means the default.
    pub reply_budget_ask: String,
    /// The stored reply budget of the discovery review; empty means the
    /// default.
    pub reply_budget_discovery: String,
    /// The stored reply budget of one formula suggestion; empty means the
    /// default.
    pub reply_budget_formula: String,
    /// The stored reply budget of one instrument outlook; empty means the
    /// default.
    pub reply_budget_outlook: String,
    /// The stored reply budget of one world-event scan; empty means the default.
    pub reply_budget_scan: String,
    /// The stored reply budget of one weekly review note; empty means the
    /// default.
    pub reply_budget_review: String,
    /// The built-in reply budget of each job, shown as the form's hints.
    pub reply_budget_defaults: ReplyBudgetDefaults,
    /// The largest reply budget the server accepts, in tokens.
    pub reply_budget_max: u32,
}

/// The built-in reply budget of each AI job, in tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyBudgetDefaults {
    /// The daily brief.
    pub digest: u32,
    /// One instrument's investment call.
    pub call: u32,
    /// One news item's impact reading.
    pub news: u32,
    /// A question in the ask box.
    pub ask: u32,
    /// The discovery review.
    pub discovery: u32,
    /// One formula suggestion.
    pub formula: u32,
    /// One instrument outlook.
    pub outlook: u32,
    /// One world-event scan.
    pub scan: u32,
    /// One weekly review note.
    pub review: u32,
}

/// The AI settings as they stand.
pub(crate) async fn view(state: &AppState) -> ApiResult<AiView> {
    Ok(AiView {
        provider: ai::text_or(state, ai::PROVIDER, ai::DEFAULT_PROVIDER).await?,
        anthropic_model: ai::text_or(state, ai::ANTHROPIC_MODEL, ai::DEFAULT_ANTHROPIC_MODEL)
            .await?,
        anthropic_key_set: settings::get(&state.pool, ai::ANTHROPIC_KEY)
            .await?
            .is_some(),
        anthropic_base: ai::text_or(state, ai::ANTHROPIC_BASE_SETTING, ai::ANTHROPIC_BASE).await?,
        openai_base: ai::text_or(state, ai::OPENAI_BASE, ai::DEFAULT_OPENAI_BASE).await?,
        openai_model: ai::text_or(state, ai::OPENAI_MODEL, "").await?,
        openai_key_set: settings::get(&state.pool, ai::OPENAI_KEY).await?.is_some(),
        opencode_base: ai::text_or(state, ai::OPENCODE_BASE, ai::DEFAULT_OPENCODE_BASE).await?,
        opencode_model: ai::text_or(state, ai::OPENCODE_MODEL, "").await?,
        opencode_key_set: settings::get(&state.pool, ai::OPENCODE_KEY)
            .await?
            .is_some(),
        exa_key_set: settings::get(&state.pool, crate::search::settings::EXA_KEY)
            .await?
            .is_some(),
        exa_base: ai::text_or(
            state,
            crate::search::settings::EXA_BASE,
            crate::search::LIVE_URL,
        )
        .await?,
        scheduled_search: crate::search::settings::scheduled(state).await?,
        search_price_eur: ai::text_or(
            state,
            crate::search::settings::SEARCH_PRICE_EUR,
            &crate::search::settings::DEFAULT_SEARCH_PRICE.to_string(),
        )
        .await?,
        search_price_default: crate::search::settings::DEFAULT_SEARCH_PRICE.to_string(),
        search_price_max: crate::search::settings::MAX_SEARCH_PRICE.to_string(),
        cap_eur: ai::text_or(state, ai::CAP_EUR, ai::DEFAULT_CAP_EUR).await?,
        prices: ai::text_or(state, ai::PRICES, "").await?,
        reply_budget_digest: ai::text_or(state, ai::REPLY_BUDGET_DIGEST, "").await?,
        reply_budget_call: ai::text_or(state, ai::REPLY_BUDGET_CALL, "").await?,
        reply_budget_news: ai::text_or(state, ai::REPLY_BUDGET_NEWS, "").await?,
        reply_budget_ask: ai::text_or(state, ai::REPLY_BUDGET_ASK, "").await?,
        reply_budget_discovery: ai::text_or(state, ai::REPLY_BUDGET_DISCOVERY, "").await?,
        reply_budget_formula: ai::text_or(state, ai::REPLY_BUDGET_FORMULA, "").await?,
        reply_budget_outlook: ai::text_or(state, ai::REPLY_BUDGET_OUTLOOK, "").await?,
        reply_budget_scan: ai::text_or(state, ai::REPLY_BUDGET_SCAN, "").await?,
        reply_budget_review: ai::text_or(state, ai::REPLY_BUDGET_REVIEW, "").await?,
        reply_budget_defaults: ReplyBudgetDefaults {
            digest: ai::Job::Digest.default_tokens(),
            call: ai::Job::Call.default_tokens(),
            news: ai::Job::News.default_tokens(),
            ask: ai::Job::Ask.default_tokens(),
            discovery: ai::Job::Discovery.default_tokens(),
            formula: ai::Job::Formula.default_tokens(),
            outlook: ai::Job::Outlook.default_tokens(),
            scan: ai::Job::Scan.default_tokens(),
            review: ai::Job::Review.default_tokens(),
        },
        reply_budget_max: ai::MAX_REPLY_TOKENS,
    })
}

/// What a patch does to a sealed key field.
#[derive(Debug)]
pub(crate) enum KeyChange {
    /// The field was absent; the stored key stays.
    Keep,
    /// The field was empty; the stored key goes.
    Clear,
    /// The field carried a key; it is sealed and stored.
    Store(String),
}

/// One patch's AI changes, validated.
#[derive(Debug)]
pub(crate) struct Changes {
    pub provider: Option<String>,
    pub anthropic_model: Option<String>,
    pub anthropic_base: Option<String>,
    pub anthropic_key: KeyChange,
    pub openai_base: Option<String>,
    pub openai_model: Option<String>,
    pub openai_key: KeyChange,
    pub opencode_base: Option<String>,
    pub opencode_model: Option<String>,
    pub opencode_key: KeyChange,
    pub cap: Option<Decimal>,
    pub prices: Option<String>,
    pub reply_budget_digest: Option<String>,
    pub reply_budget_call: Option<String>,
    pub reply_budget_news: Option<String>,
    pub reply_budget_ask: Option<String>,
    pub reply_budget_discovery: Option<String>,
    pub reply_budget_formula: Option<String>,
    pub reply_budget_outlook: Option<String>,
    pub reply_budget_scan: Option<String>,
    pub reply_budget_review: Option<String>,
    pub exa_key: KeyChange,
    pub exa_base: Option<String>,
    pub scheduled_search: Option<bool>,
    pub search_price: Option<String>,
}

/// Checks every AI field of `patch`; nothing is stored here.
pub(crate) fn prepare(state: &AppState, patch: &SettingsPatch) -> ApiResult<Changes> {
    Ok(Changes {
        provider: patch
            .ai_provider
            .as_deref()
            .map(|text| check_provider(text.trim()))
            .transpose()?,
        anthropic_model: patch
            .ai_anthropic_model
            .as_deref()
            .map(|text| text.trim().to_owned()),
        anthropic_base: patch
            .ai_anthropic_base
            .as_deref()
            .map(|text| ai::endpoint::stored(text.trim()))
            .transpose()?,
        anthropic_key: seal_field(
            state,
            patch.ai_anthropic_key.as_deref(),
            ai::ANTHROPIC_KEY_PURPOSE,
        )?,
        openai_base: patch
            .ai_openai_base
            .as_deref()
            .map(|text| ai::endpoint::stored(text.trim()))
            .transpose()?,
        openai_model: patch
            .ai_openai_model
            .as_deref()
            .map(|text| text.trim().to_owned()),
        openai_key: seal_field(
            state,
            patch.ai_openai_key.as_deref(),
            ai::OPENAI_KEY_PURPOSE,
        )?,
        opencode_base: patch
            .ai_opencode_base
            .as_deref()
            .map(|text| ai::endpoint::stored(text.trim()))
            .transpose()?,
        opencode_model: patch
            .ai_opencode_model
            .as_deref()
            .map(|text| text.trim().to_owned()),
        opencode_key: seal_field(
            state,
            patch.ai_opencode_key.as_deref(),
            ai::OPENCODE_KEY_PURPOSE,
        )?,
        cap: patch
            .ai_cap_eur
            .as_deref()
            .map(|text| check_cap(text.trim()))
            .transpose()?,
        prices: patch
            .ai_prices
            .as_deref()
            .map(|text| check_prices(text.trim()))
            .transpose()?,
        reply_budget_digest: budget_field(patch.ai_reply_budget_digest.as_deref())?,
        reply_budget_call: budget_field(patch.ai_reply_budget_call.as_deref())?,
        reply_budget_news: budget_field(patch.ai_reply_budget_news.as_deref())?,
        reply_budget_ask: budget_field(patch.ai_reply_budget_ask.as_deref())?,
        reply_budget_discovery: budget_field(patch.ai_reply_budget_discovery.as_deref())?,
        reply_budget_formula: budget_field(patch.ai_reply_budget_formula.as_deref())?,
        reply_budget_outlook: budget_field(patch.ai_reply_budget_outlook.as_deref())?,
        reply_budget_scan: budget_field(patch.ai_reply_budget_scan.as_deref())?,
        reply_budget_review: budget_field(patch.ai_reply_budget_review.as_deref())?,
        exa_key: seal_field(
            state,
            patch.ai_exa_key.as_deref(),
            crate::search::settings::EXA_KEY_PURPOSE,
        )?,
        exa_base: patch
            .ai_exa_base
            .as_deref()
            .map(|text| ai::endpoint::stored(text.trim()))
            .transpose()?,
        scheduled_search: patch.ai_scheduled_search,
        search_price: patch
            .ai_search_price_eur
            .as_deref()
            .map(|text| check_search_price(text.trim()))
            .transpose()?,
    })
}

/// Stores the validated AI changes and audits each one.
pub(crate) async fn apply(state: &AppState, user_id: i64, changes: &Changes) -> ApiResult<()> {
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
    if let Some(base) = &changes.opencode_base {
        store(state, ai::OPENCODE_BASE, base, user_id, "base").await?;
    }
    if let Some(model) = &changes.opencode_model {
        store(state, ai::OPENCODE_MODEL, model, user_id, "model").await?;
    }
    if let Some(cap) = changes.cap {
        store(state, ai::CAP_EUR, &cap.to_string(), user_id, "cap_eur").await?;
    }
    if let Some(prices) = &changes.prices {
        store(state, ai::PRICES, prices, user_id, "prices").await?;
    }
    if let Some(on) = changes.scheduled_search {
        let value = if on { "on" } else { "off" };
        store(
            state,
            crate::search::settings::SCHEDULED_SEARCH,
            value,
            user_id,
            "scheduled_search",
        )
        .await?;
    }
    if let Some(price) = &changes.search_price {
        store(
            state,
            crate::search::settings::SEARCH_PRICE_EUR,
            price,
            user_id,
            "search_price_eur",
        )
        .await?;
    }
    if let Some(base) = &changes.exa_base {
        store(
            state,
            crate::search::settings::EXA_BASE,
            base,
            user_id,
            "exa_base",
        )
        .await?;
    }
    for (key, value) in [
        (ai::REPLY_BUDGET_DIGEST, &changes.reply_budget_digest),
        (ai::REPLY_BUDGET_CALL, &changes.reply_budget_call),
        (ai::REPLY_BUDGET_NEWS, &changes.reply_budget_news),
        (ai::REPLY_BUDGET_ASK, &changes.reply_budget_ask),
        (ai::REPLY_BUDGET_DISCOVERY, &changes.reply_budget_discovery),
        (ai::REPLY_BUDGET_FORMULA, &changes.reply_budget_formula),
        (ai::REPLY_BUDGET_OUTLOOK, &changes.reply_budget_outlook),
        (ai::REPLY_BUDGET_SCAN, &changes.reply_budget_scan),
        (ai::REPLY_BUDGET_REVIEW, &changes.reply_budget_review),
    ] {
        if let Some(value) = value {
            store(state, key, value, user_id, "reply_budget").await?;
        }
    }
    for (key, change) in [
        (ai::ANTHROPIC_KEY, &changes.anthropic_key),
        (ai::OPENAI_KEY, &changes.openai_key),
        (ai::OPENCODE_KEY, &changes.opencode_key),
        (crate::search::settings::EXA_KEY, &changes.exa_key),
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
fn seal_field(state: &AppState, text: Option<&str>, purpose: &str) -> ApiResult<KeyChange> {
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
        "the AI provider is `anthropic`, `openai`, or `opencode-go`",
    ))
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

/// One checked reply-budget field.
fn budget_field(text: Option<&str>) -> ApiResult<Option<String>> {
    text.map(|text| check_reply_budget(text.trim())).transpose()
}

/// A reply budget: empty clears it to the default, otherwise a whole number of
/// tokens in the accepted range.
fn check_reply_budget(text: &str) -> ApiResult<String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    let tokens = ai::parse_reply_budget(text).ok_or_else(|| {
        ApiError::bad_request(
            "invalid_reply_budget",
            format!(
                "a reply budget is a whole number of tokens from 1 to {}",
                ai::MAX_REPLY_TOKENS
            ),
        )
    })?;
    Ok(tokens.to_string())
}

/// A search price: empty clears it to the default, otherwise an amount in EUR
/// from zero to the accepted maximum.
fn check_search_price(text: &str) -> ApiResult<String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    crate::search::settings::parse_price(text)
        .map(|price| price.to_string())
        .ok_or_else(|| {
            ApiError::bad_request(
                "invalid_search_price",
                format!(
                    "the search price is an amount in EUR from 0 to {}",
                    crate::search::settings::MAX_SEARCH_PRICE
                ),
            )
        })
}
