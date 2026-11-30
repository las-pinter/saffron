//! One call: the cap check, the provider call, and the log row.

use std::{collections::BTreeMap, time::Instant};

use axum::http::StatusCode;
use rust_decimal::Decimal;
use saffron_ai::{AiError, ChatRequest, ChatResponse};
use saffron_db::{
    ai_calls::{self, Entry, Status},
    time,
};

use crate::{
    error::{ApiError, ApiResult},
    state::AppState,
};

use super::{cap, config, price_overrides, spent};

/// One AI call to make.
#[derive(Debug)]
pub struct Call<'a> {
    /// Who asked; `None` for a scheduled job.
    pub user_id: Option<i64>,
    /// What the call is for, such as `digest` or `ask`.
    pub purpose: &'a str,
    /// The prompt, already in the caller's privacy form.
    pub request: ChatRequest,
}

/// Makes one call, refuses it when the month's budget is spent, and logs it.
pub async fn complete(state: &AppState, call: Call<'_>) -> ApiResult<ChatResponse> {
    let Some(config) = config(state).await? else {
        return Err(ApiError::bad_request(
            "ai_not_configured",
            "set an AI provider under Settings first",
        ));
    };
    let budget = cap(state).await?;
    // Read the overrides early: they price the reply, and an unreadable setting
    // must not discard a reply the provider billed.
    let overrides = overrides_or_builtin(state).await;
    let priced = saffron_ai::pricing::price(&config.model, &overrides).is_some();
    // One call at a time, so two calls cannot both pass the cap unharmed.
    let _gate = state.ai_calls.lock().await;
    let now = state.clock.now();
    let already = spent(state, now).await?;
    let provider = config.kind.as_str().to_owned();
    let model = config.model.clone();
    let at = time::to_text(now);
    if already >= budget {
        log(
            state,
            Entry {
                at: &at,
                user_id: call.user_id,
                provider: &provider,
                model: &model,
                purpose: call.purpose,
                input_tokens: 0,
                output_tokens: 0,
                cost_eur: Decimal::ZERO,
                duration_ms: 0,
                status: Status::Refused,
                error_code: Some("ai_cap_reached"),
                price_known: priced,
            },
        )
        .await;
        return Err(ApiError::new(
            StatusCode::PAYMENT_REQUIRED,
            "ai_cap_reached",
            format!("the monthly AI budget is spent ({already:.2} of {budget:.2} EUR)"),
        ));
    }
    let started = Instant::now();
    let outcome = saffron_ai::provider::complete(&config, &call.request).await;
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let finished = time::to_text(state.clock.now());
    match outcome {
        Ok(reply) => {
            let cost = saffron_ai::pricing::price(&model, &overrides)
                .map_or(Decimal::ZERO, |price| {
                    saffron_ai::pricing::cost(reply.input_tokens, reply.output_tokens, price)
                });
            log(
                state,
                Entry {
                    at: &finished,
                    user_id: call.user_id,
                    provider: &provider,
                    model: &model,
                    purpose: call.purpose,
                    input_tokens: reply.input_tokens,
                    output_tokens: reply.output_tokens,
                    cost_eur: cost,
                    duration_ms,
                    status: Status::Ok,
                    error_code: None,
                    price_known: priced,
                },
            )
            .await;
            Ok(reply)
        }
        Err(error) => {
            let (code, status) = failure(&error);
            log(
                state,
                Entry {
                    at: &finished,
                    user_id: call.user_id,
                    provider: &provider,
                    model: &model,
                    purpose: call.purpose,
                    input_tokens: 0,
                    output_tokens: 0,
                    cost_eur: Decimal::ZERO,
                    duration_ms,
                    status: Status::Error,
                    error_code: Some(code),
                    price_known: priced,
                },
            )
            .await;
            Err(ApiError::new(status, code, error.to_string()))
        }
    }
}

/// Records an answer that parsed into nothing, so the log shows both the spend
/// and the drop.
pub async fn note_unreadable(
    state: &AppState,
    user_id: Option<i64>,
    purpose: &str,
    model: &str,
) -> ApiResult<()> {
    let overrides = overrides_or_builtin(state).await;
    let priced = saffron_ai::pricing::price(model, &overrides).is_some();
    let provider = config(state)
        .await?
        .map_or_else(String::new, |config| config.kind.as_str().to_owned());
    let at = time::to_text(state.clock.now());
    log(
        state,
        Entry {
            at: &at,
            user_id,
            provider: &provider,
            model,
            purpose,
            input_tokens: 0,
            output_tokens: 0,
            cost_eur: Decimal::ZERO,
            duration_ms: 0,
            status: Status::Error,
            error_code: Some("call_unreadable"),
            price_known: priced,
        },
    )
    .await;
    Ok(())
}

/// The price overrides, or the built-in table when the stored text is unreadable.
async fn overrides_or_builtin(state: &AppState) -> BTreeMap<String, saffron_ai::pricing::Price> {
    match price_overrides(state).await {
        Ok(overrides) => overrides,
        Err(error) => {
            tracing::error!(%error, "the stored AI prices are unreadable; the built-in table is used");
            BTreeMap::new()
        }
    }
}

/// The status and code a provider failure stands for.
fn failure(error: &AiError) -> (&'static str, StatusCode) {
    match error {
        AiError::NotConfigured => ("ai_not_configured", StatusCode::BAD_REQUEST),
        AiError::RateLimited => ("ai_rate_limited", StatusCode::SERVICE_UNAVAILABLE),
        AiError::Refused(_) => ("ai_refused", StatusCode::BAD_GATEWAY),
        AiError::Unavailable(_) => ("ai_unavailable", StatusCode::BAD_GATEWAY),
        AiError::Invalid(_) => ("ai_invalid_reply", StatusCode::BAD_GATEWAY),
    }
}

/// Writes one log row; a failure is logged, never allowed to hide the call's
/// outcome.
async fn log(state: &AppState, entry: Entry<'_>) {
    if let Err(error) = ai_calls::record(&state.pool, &entry).await {
        tracing::error!(%error, "the AI call log could not be written");
    }
}
