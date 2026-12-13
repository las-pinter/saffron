//! The prompt a scan asks with, and the way it is asked: the search route the
//! administrator's switch allows, and one retry for an answer that does not
//! read.

use axum::http::StatusCode;
use saffron_ai::{
    ChatRequest, Message,
    prompt::NewsReading,
    scan::{Bucket, ScanFacts, scan_message},
};
use saffron_db::{decimal, news, portfolios::Portfolio, reasons};

use crate::{
    ai::{self, Call as AiCall, complete},
    error::{ApiError, ApiResult},
    exposure,
    state::AppState,
};

use super::{
    NEWS_ITEMS, PURPOSE,
    holdings::Held,
    reading::{self},
};

/// The prompt one scan asks with.
pub(super) async fn prompt(
    state: &AppState,
    portfolio: &Portfolio,
    held: &[Held],
    user_id: i64,
) -> ApiResult<(ChatRequest, String)> {
    let exposure = exposure::view(state, portfolio).await?;
    let ids: Vec<i64> = held.iter().map(|row| row.instrument_id).collect();
    let items = news::for_instruments(&state.pool, &ids, NEWS_ITEMS).await?;
    let news: Vec<NewsReading<'_>> = items
        .iter()
        .map(|(item, _)| NewsReading {
            title: &item.title,
            summary: item.summary.as_deref(),
            source: &item.source,
            published_at: &item.published_at,
        })
        .collect();
    let privacy = ai::privacy(state, user_id).await?;
    let regions: Vec<Bucket<'_>> = buckets(&exposure.regions);
    let sectors: Vec<Bucket<'_>> = buckets(&exposure.sectors);
    let currencies: Vec<Bucket<'_>> = buckets(&exposure.currencies);
    let holdings: Vec<saffron_ai::prompt::HoldingLine> = held
        .iter()
        .map(|row| saffron_ai::prompt::HoldingLine {
            name: row.name.clone(),
            value: decimal::from_text(&row.value).ok(),
            weight: decimal::from_text(&row.percent).ok(),
        })
        .collect();
    let written = reasons::all(&state.pool, portfolio.id).await?;
    let paired: Vec<(i64, saffron_ai::scan::ReasonLine)> = held
        .iter()
        .filter_map(|row| {
            written.get(&row.instrument_id).map(|stored| {
                (
                    row.instrument_id,
                    saffron_ai::scan::ReasonLine {
                        name: row.name.clone(),
                        reason: stored.reason.clone(),
                        broken: stored.broken_at.is_some(),
                    },
                )
            })
        })
        .collect();
    let reasons: Vec<saffron_ai::scan::ReasonLine> =
        paired.iter().map(|(_, line)| line.clone()).collect();
    let facts = ScanFacts {
        currency: &exposure.base_currency,
        regions: &regions,
        sectors: &sectors,
        currencies: &currencies,
        holdings: &holdings,
        reasons: &reasons,
    };
    // The facts are stored with the scan, so a later reader knows what the model
    // was given: the exposure snapshot and the news items by id.
    let snapshot = serde_json::json!({
        "currency": exposure.base_currency,
        "regions": exposure.regions,
        "sectors": exposure.sectors,
        "currencies": exposure.currencies,
        "news": items.iter().map(|(item, _)| item.id).collect::<Vec<i64>>(),
        "reasons": paired.iter().map(|(instrument_id, line)| serde_json::json!({
            "instrument_id": instrument_id,
            "broken": line.broken,
        })).collect::<Vec<_>>(),
    })
    .to_string();
    let request = ChatRequest {
        system: Some(saffron_ai::scan::SCAN_SYSTEM.to_owned()),
        session: None,
        messages: vec![Message::user(scan_message(&facts, &news, privacy))],
        tools: Vec::new(),
        max_tokens: ai::reply_budget(state, ai::Job::Scan).await?,
        web_search: false,
    };
    Ok((request, snapshot))
}

fn buckets(views: &[exposure::BucketView]) -> Vec<Bucket<'_>> {
    views
        .iter()
        // The sentinel names no exposure, so the model is never told to copy it.
        .filter(|bucket| bucket.key != exposure::UNKNOWN)
        .map(|bucket| Bucket {
            key: &bucket.key,
            percent: &bucket.percent,
        })
        .collect()
}

/// Asks once, then once more when the answer is unreadable, and drops it when
/// the second answer is unreadable too.
pub(super) async fn ask_model(
    state: &AppState,
    request: &ChatRequest,
    user_id: i64,
) -> ApiResult<(reading::Reading, String)> {
    let route = search_route(state).await?;
    let mut last = String::new();
    for attempt in 0..2 {
        // The retry spends no more searches: the budget belongs to the scan.
        let route = if attempt == 0 { route } else { Search::None };
        let reply = match route {
            Search::Exa => {
                ai::converse(
                    state,
                    ai::Loop {
                        user_id: Some(user_id),
                        purpose: PURPOSE,
                        system: request.system.clone().unwrap_or_default(),
                        session: request.session.clone(),
                        messages: request.messages.clone(),
                        tools: ai::search_tools(),
                        max_tokens: request.max_tokens,
                        searches: SEARCHES,
                        rounds: ROUNDS,
                    },
                )
                .await?
            }
            Search::Native | Search::None => {
                complete(
                    state,
                    AiCall {
                        user_id: Some(user_id),
                        purpose: PURPOSE,
                        request: ChatRequest {
                            web_search: route == Search::Native,
                            ..request.clone()
                        },
                    },
                )
                .await?
            }
        };
        if let Some(reading) = reading::parse(&reply.text) {
            return Ok((reading, reply.model));
        }
        last = reply.model;
    }
    ai::note_unreadable(state, Some(user_id), PURPOSE, &last).await?;
    Err(ApiError::new(
        StatusCode::BAD_GATEWAY,
        "scan_unreadable",
        "the model did not answer with a readable scan",
    ))
}

/// How a scan may search when the administrator's switch is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Search {
    /// No search: the switch is off or there is nothing to search with.
    None,
    /// The provider's own web search tool.
    Native,
    /// Exa through the shared search loop, for a provider without one.
    Exa,
}

/// How many searches one scan may spend through the Exa tool loop.
const SEARCHES: usize = 3;

/// How many tool rounds the Exa loop may take.
const ROUNDS: usize = 2;

/// The search route for a scan: the administrator's switch, then the provider's
/// own tool when it has one, else Exa when a key is set.
pub(super) async fn search_route(state: &AppState) -> ApiResult<Search> {
    if !crate::search::settings::scheduled(state).await? {
        return Ok(Search::None);
    }
    let Some(config) = ai::config(state).await? else {
        return Ok(Search::None);
    };
    let exa = crate::search::settings::key(state).await?.is_some();
    Ok(search_choice(ai::search_capable(&config), exa))
}

/// The route the switch and the provider allow: the provider's own tool wins,
/// and Exa is the fallback for a provider without one.
pub(super) const fn search_choice(native: bool, exa: bool) -> Search {
    if native {
        Search::Native
    } else if exa {
        Search::Exa
    } else {
        Search::None
    }
}
