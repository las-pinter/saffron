//! Writing one digest: the brief, the provider call, the store, and the push.

use saffron_ai::{
    ChatRequest, Message,
    digest::{DigestFacts, DigestNews, digest_message},
    prompt::NewsReading,
};
use saffron_db::{alerts, calls, digests, portfolios::Portfolio, settings, time};

use crate::{
    ai::{Call as AiCall, complete},
    error::{ApiError, ApiResult},
    state::AppState,
};

/// What a digest request is logged under.
pub const PURPOSE: &str = "digest";
/// How many news items the brief carries.
const NEWS_ITEMS: i64 = 5;
/// How many alerts the brief carries.
const ALERT_ITEMS: i64 = 10;
/// How many calls the brief carries.
const CALL_ITEMS: i64 = 5;

/// Who asked for a digest, and what may be reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Run {
    /// The daily job: a digest already stored for today is left alone, so a
    /// retry or a restart never rewrites a brief or spends twice.
    Daily,
    /// A manual run: today's digest is rewritten, and the call is logged under
    /// the editor who asked.
    Manual { user_id: i64 },
}

impl Run {
    /// The user the AI call is logged under; a scheduled job has none.
    const fn user(self) -> Option<i64> {
        match self {
            Self::Daily => None,
            Self::Manual { user_id } => Some(user_id),
        }
    }
}

/// The settings key that records the day a portfolio's brief failed for good,
/// so a broken brief in one portfolio does not make the others wait.
pub(super) fn skip_key(portfolio_id: i64) -> String {
    format!("digest.skip.{portfolio_id}")
}

/// Writes and stores `portfolio`'s digest for the local day, and pushes it when
/// ntfy is configured. A [`Run::Daily`] call returns `None` when today's digest
/// is already stored.
pub async fn run_portfolio(
    state: &AppState,
    portfolio: &Portfolio,
    run: Run,
) -> ApiResult<Option<digests::Digest>> {
    // One digest at a time, so a manual run and the daily one cannot both spend.
    let _write = state.digest_runs.lock().await;
    let now = state.clock.now();
    let day = now
        .to_zoned_datetime(state.timezone.clone())
        .date()
        .to_string();
    // The check sits inside the lock: a manual run that finished while the daily
    // tick waited is seen here, not by a check before the lock.
    if run == Run::Daily {
        let skipped = settings::get(&state.pool, &skip_key(portfolio.id))
            .await?
            .as_deref()
            == Some(day.as_str());
        let stored = digests::latest(&state.pool, portfolio.id)
            .await?
            .is_some_and(|digest| digest.day == day);
        if skipped || stored {
            return Ok(None);
        }
    }
    let request = brief(state, portfolio).await?;
    let reply = converse(state, run, request).await?;
    let text = reply.text.trim();
    if text.is_empty() {
        return Err(ApiError::new(
            axum::http::StatusCode::BAD_GATEWAY,
            "ai_blank_brief",
            "the model wrote no brief",
        ));
    }
    let stored = digests::store(
        &state.pool,
        &digests::Digest {
            id: 0,
            portfolio_id: portfolio.id,
            day,
            text: text.to_owned(),
            model: reply.model,
            created_at: time::to_text(now),
        },
    )
    .await?;
    crate::notify::push_digest(state, &portfolio.name, &stored.text).await;
    Ok(Some(stored))
}

/// How many tool rounds the brief may take before its closing answer.
const ROUNDS: usize = 3;
/// How many searches one brief may spend.
const SEARCHES: usize = 3;

/// Writes the brief through the search loop: at most [`SEARCHES`] searches,
/// then one closing answer without tools. The admin switch and an Exa key
/// decide whether the loop runs at all.
async fn converse(
    state: &AppState,
    run: Run,
    request: ChatRequest,
) -> ApiResult<saffron_ai::ChatResponse> {
    if !crate::ai::scheduled_search(state).await? {
        return complete(
            state,
            AiCall {
                user_id: run.user(),
                purpose: PURPOSE,
                request,
            },
        )
        .await;
    }
    let system = request.system.clone().unwrap_or_default();
    let max_tokens = request.max_tokens;
    let session = request.session.clone();
    let mut messages = request.messages;
    let tools = crate::ai::search_tools();
    let mut searches = 0;
    let mut sources: Vec<String> = Vec::new();
    for _ in 0..ROUNDS {
        let reply = complete(
            state,
            AiCall {
                user_id: run.user(),
                purpose: PURPOSE,
                request: ChatRequest {
                    system: Some(system.clone()),
                    session: session.clone(),
                    messages: messages.clone(),
                    tools: tools.clone(),
                    max_tokens,
                    web_search: false,
                },
            },
        )
        .await?;
        if reply.tool_calls.is_empty() {
            return Ok(saffron_ai::ChatResponse { sources, ..reply });
        }
        messages.push(Message {
            role: saffron_ai::Role::Assistant,
            content: reply.text,
            tool_calls: reply.tool_calls.clone(),
            tool_call_id: None,
            tool_error: false,
        });
        for call in reply.tool_calls {
            if searches >= SEARCHES {
                messages.push(Message::tool_error(
                    call.id,
                    "the search budget is spent; answer with what you have",
                ));
                continue;
            }
            searches += 1;
            let (result, failed) =
                crate::ai::run_tool(state, run.user(), &call, &mut sources).await;
            messages.push(if failed {
                Message::tool_error(call.id, result)
            } else {
                Message::tool(call.id, result)
            });
        }
        if searches >= SEARCHES {
            break;
        }
    }
    let reply = complete(
        state,
        AiCall {
            user_id: run.user(),
            purpose: PURPOSE,
            request: ChatRequest {
                system: Some(crate::ai::closing_system(&system)),
                session,
                messages,
                tools: Vec::new(),
                max_tokens,
                web_search: false,
            },
        },
    )
    .await?;
    Ok(saffron_ai::ChatResponse { sources, ..reply })
}

/// The prompt one digest is written from.
async fn brief(state: &AppState, portfolio: &Portfolio) -> ApiResult<ChatRequest> {
    let view = crate::positions::view(state, portfolio).await?;
    let lines = crate::positions::sorted_lines(state, portfolio, &view).await?;
    let block = saffron_ai::prompt::portfolio_summary(&lines, false, &view.base_currency);
    let mut summary = format!(
        "Total value: {} {}\n{block}",
        view.total, view.base_currency
    );
    if let Some(value) = &view.day_change_value {
        let percent = view
            .day_change_percent
            .as_deref()
            .and_then(|text| saffron_db::decimal::from_text(text).ok())
            .map(|value| saffron_db::decimal::to_text(value.round_dp(2)));
        // Without a prior day there is no percent, and the line says only the
        // amount rather than a made-up figure.
        let line = match percent {
            Some(percent) => format!("Day change: {value} {} ({percent}%)\n", view.base_currency),
            None => format!("Day change: {value} {}\n", view.base_currency),
        };
        summary.push_str(&line);
    }
    // The daily alert pass runs at 22:00, so the brief looks back a full day,
    // not from local midnight.
    let since = time::to_text(state.clock.now() - jiff::SignedDuration::from_hours(24));
    let alerts = alerts::recent(&state.pool, portfolio.id, ALERT_ITEMS, false).await?;
    let alerts: Vec<String> = alerts
        .iter()
        .filter(|alert| alert.fired_at >= since)
        .map(|alert| alert_line(&portfolio.name, alert))
        .collect();
    let news = crate::news::read::for_portfolio(state, portfolio.id, NEWS_ITEMS, None).await?;
    let readings: Vec<String> = news
        .iter()
        .map(|item| {
            item.analysis.as_ref().map_or_else(String::new, |analysis| {
                format!(
                    "{} ({}, impact {}, {})",
                    analysis.summary, analysis.sentiment, analysis.impact, analysis.confidence
                )
            })
        })
        .collect();
    let news: Vec<DigestNews<'_>> = news
        .iter()
        .zip(&readings)
        .map(|(item, reading)| DigestNews {
            item: NewsReading {
                title: &item.title,
                summary: item.summary.as_deref(),
                source: &item.source,
                published_at: &item.published_at,
            },
            reading: (!reading.is_empty()).then_some(reading.as_str()),
        })
        .collect();
    let calls = calls::for_portfolio(&state.pool, portfolio.id, CALL_ITEMS).await?;
    let calls: Vec<String> = calls
        .iter()
        .map(|call| {
            format!(
                "{}: {}, {}, called {}",
                call.instrument_name,
                call.direction.as_str(),
                call.confidence.as_str(),
                call.called_on
            )
        })
        .collect();
    let facts = DigestFacts {
        portfolio: &portfolio.name,
        summary: &summary,
        alerts: &alerts,
        news: &news,
        calls: &calls,
    };
    Ok(ChatRequest {
        system: Some(saffron_ai::digest::DIGEST_SYSTEM.to_owned()),
        session: None,
        messages: vec![Message::user(digest_message(&facts))],
        tools: Vec::new(),
        max_tokens: crate::ai::reply_budget(state, crate::ai::Job::Digest).await?,
        web_search: false,
    })
}

/// One alert as the brief names it, with the same sentence a push carries.
fn alert_line(portfolio: &str, alert: &alerts::Alert) -> String {
    let instrument = alert
        .instrument_name
        .as_deref()
        .zip(alert.instrument_currency.as_deref());
    crate::notify::text_of(portfolio, alert, instrument).1
}
