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
    let row = Row {
        at: &finished,
        user_id: call.user_id,
        provider: &provider,
        model: &model,
        purpose: call.purpose,
        price_known: priced,
        duration_ms,
    };
    let overrides = &overrides;
    match outcome {
        Ok(reply) => {
            let usage = saffron_ai::Usage {
                input_tokens: reply.input_tokens,
                output_tokens: reply.output_tokens,
                searches: reply.searches,
            };
            record(state, row, usage, Status::Ok, None, overrides).await;
            Ok(reply)
        }
        Err(error) => {
            let (code, status) = failure(&error);
            // A failure can still be billed: a paused or unusable searched reply.
            let usage = error.usage().unwrap_or_default();
            record(state, row, usage, Status::Error, Some(code), overrides).await;
            Err(ApiError::new(status, code, error.to_string()))
        }
    }
}

/// The fields of a log row that both outcomes share.
struct Row<'a> {
    at: &'a str,
    user_id: Option<i64>,
    provider: &'a str,
    model: &'a str,
    purpose: &'a str,
    price_known: bool,
    duration_ms: u64,
}

/// Writes the one log row of a finished call, costed from its billed usage.
async fn record(
    state: &AppState,
    row: Row<'_>,
    usage: saffron_ai::Usage,
    status: Status,
    error_code: Option<&'static str>,
    overrides: &BTreeMap<String, saffron_ai::pricing::Price>,
) {
    log(
        state,
        Entry {
            at: row.at,
            user_id: row.user_id,
            provider: row.provider,
            model: row.model,
            purpose: row.purpose,
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
            cost_eur: cost(
                row.model,
                overrides,
                usage.input_tokens,
                usage.output_tokens,
                usage.searches,
            ),
            duration_ms: row.duration_ms,
            status,
            error_code,
            price_known: row.price_known,
        },
    )
    .await;
}

/// The provider name one web search is logged under.
const SEARCH_PROVIDER: &str = "exa";
/// The model name one web search is logged under.
const SEARCH_MODEL: &str = "search";
/// The purpose one web search is logged under.
pub const SEARCH_PURPOSE: &str = "search";

/// Checks the month's budget for one more search and answers the price it
/// costs and the gate it holds. The caller keeps the gate across the search and
/// its log, as a provider call does, so two searches cannot both pass the cap
/// and then both spend. A spent budget is logged as a refusal and refused with
/// the code a provider call uses.
pub async fn check_search_cap(
    state: &AppState,
    user_id: Option<i64>,
) -> ApiResult<(Decimal, tokio::sync::MutexGuard<'_, ()>)> {
    let price = crate::search::settings::price(state).await?;
    let budget = cap(state).await?;
    // The gate makes the check one step against the other AI calls.
    let gate = state.ai_calls.lock().await;
    let now = state.clock.now();
    let already = spent(state, now).await?;
    if already + price > budget {
        let at = time::to_text(now);
        log(
            state,
            Entry {
                at: &at,
                user_id,
                provider: SEARCH_PROVIDER,
                model: SEARCH_MODEL,
                purpose: SEARCH_PURPOSE,
                input_tokens: 0,
                output_tokens: 0,
                cost_eur: Decimal::ZERO,
                duration_ms: 0,
                status: Status::Refused,
                error_code: Some("ai_cap_reached"),
                price_known: true,
            },
        )
        .await;
        return Err(ApiError::new(
            StatusCode::PAYMENT_REQUIRED,
            "ai_cap_reached",
            format!("the monthly AI budget is spent ({already:.2} of {budget:.2} EUR)"),
        ));
    }
    Ok((price, gate))
}

/// Records one finished search: its price when it answered, nothing when it
/// failed.
pub async fn log_search(
    state: &AppState,
    user_id: Option<i64>,
    price: Decimal,
    duration_ms: u64,
    error_code: Option<&'static str>,
) {
    let at = time::to_text(state.clock.now());
    log(
        state,
        Entry {
            at: &at,
            user_id,
            provider: SEARCH_PROVIDER,
            model: SEARCH_MODEL,
            purpose: SEARCH_PURPOSE,
            input_tokens: 0,
            output_tokens: 0,
            cost_eur: if error_code.is_some() {
                Decimal::ZERO
            } else {
                price
            },
            duration_ms,
            status: if error_code.is_some() {
                Status::Error
            } else {
                Status::Ok
            },
            error_code,
            price_known: true,
        },
    )
    .await;
}

/// What a call cost: its tokens at the model's price, plus the fee of each
/// provider-run search it ran.
fn cost(
    model: &str,
    overrides: &BTreeMap<String, saffron_ai::pricing::Price>,
    input_tokens: u64,
    output_tokens: u64,
    searches: u64,
) -> Decimal {
    let tokens = saffron_ai::pricing::price(model, overrides).map_or(Decimal::ZERO, |price| {
        saffron_ai::pricing::cost(input_tokens, output_tokens, price)
    });
    if searches == 0 {
        return tokens;
    }
    tokens + saffron_ai::pricing::search_fee() * Decimal::from(searches)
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
    let code = format!("{purpose}_unreadable");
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
            error_code: Some(&code),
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
        AiError::Invalid(_) | AiError::Incomplete { .. } => {
            ("ai_invalid_reply", StatusCode::BAD_GATEWAY)
        }
        AiError::Truncated { .. } => ("ai_reply_truncated", StatusCode::BAD_GATEWAY),
        AiError::ReasoningOnly { .. } => ("ai_reasoning_only", StatusCode::BAD_GATEWAY),
        // The question asked for a search the chosen model cannot run; the ask
        // box names it for the owner rather than reporting a provider failure.
        AiError::SearchRefused(_) => ("search_unavailable", StatusCode::BAD_REQUEST),
    }
}

/// Writes one log row; a failure is logged, never allowed to hide the call's
/// outcome.
async fn log(state: &AppState, entry: Entry<'_>) {
    if let Err(error) = ai_calls::record(&state.pool, &entry).await {
        tracing::error!(%error, "the AI call log could not be written");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stopped_or_reasoning_only_reply_has_its_own_log_code() {
        let truncated = failure(&AiError::Truncated {
            max_tokens: 600,
            usage: saffron_ai::Usage::default(),
        });
        let reasoning = failure(&AiError::ReasoningOnly {
            usage: saffron_ai::Usage::default(),
        });

        assert_eq!(truncated.0, "ai_reply_truncated");
        assert_eq!(reasoning.0, "ai_reasoning_only");
        assert_eq!(
            failure(&AiError::Invalid("the reply holds no text".to_owned())).0,
            "ai_invalid_reply"
        );
    }
}
