//! AI outlooks: on request, the model explains one instrument's risks and
//! scenarios and states its own chance for three events at three horizons.
//!
//! The prompt carries the data odds and the instrument's news; the answer is
//! checked, retried once, and stored as it was given so a later horizon can be
//! scored against what happened. An outlook is never scheduled, and it never
//! gives a buy or sell verdict.

mod reading;
mod score;

use score::{HorizonScoreView, scored};

use axum::{Json, Router, extract::State, http::StatusCode, routing::post};
use saffron_ai::{
    ChatRequest, Message,
    outlook::{HorizonFacts, OutlookFacts, outlook_message},
    prompt::NewsReading,
};
use saffron_db::{
    audit, decimal, instruments, news,
    outlooks::{self, Horizon, Outlook},
    prices::{self, Price},
    time,
};
use serde::{Deserialize, Serialize};

use crate::{
    ai::{self, Call as AiCall, complete},
    auth::extract::CurrentUser,
    error::{ApiError, ApiResult},
    odds,
    portfolios::guard::PortfolioAccess,
    request::PathParam,
    state::AppState,
    users::record_audit,
};

/// What an outlook request is logged under.
pub const PURPOSE: &str = "outlook";
/// How many news items the prompt carries.
const NEWS_ITEMS: i64 = 5;
/// How many searches one outlook may spend through the Exa tool loop, across
/// both attempts.
const SEARCHES: usize = 2;
/// How many tool rounds the Exa loop may take.
const ROUNDS: usize = 2;

/// The routes about outlooks, nested at `/portfolios/{portfolio_id}`.
pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/instruments/{instrument_id}/outlook",
        post(ask).get(latest),
    )
}

/// The path parameters of the outlook route.
#[derive(Debug, Deserialize)]
struct OutlookParams {
    instrument_id: i64,
}

/// One horizon's event probabilities, as stored and served.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProbabilityView {
    /// The horizon, in years.
    pub years: i64,
    /// The chance the return is above zero.
    pub positive: f64,
    /// The chance the instrument beats the benchmark.
    pub beats_benchmark: f64,
    /// The chance it falls twenty percent or more from its start.
    pub falls_20: f64,
    /// The horizon's score once it has passed, or `None` while unscored.
    pub score: Option<HorizonScoreView>,
}

/// One stored outlook, as the page reads it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutlookView {
    /// Row id.
    pub id: i64,
    /// The instrument the outlook is about.
    pub instrument_id: i64,
    /// The instrument's name at read time.
    pub instrument_name: String,
    /// The risks the model named.
    pub risks: Vec<String>,
    /// The bull scenario.
    pub bull: String,
    /// The base scenario.
    pub base: String,
    /// The bear scenario.
    pub bear: String,
    /// The instrument's close when the outlook was asked for.
    pub price: String,
    /// The trading day that close belongs to.
    pub price_date: String,
    /// The currency of [`Self::price`].
    pub currency: String,
    /// The benchmark the odds were measured against.
    pub benchmark_name: String,
    /// The stand-in index the data odds rested on, when a horizon used one.
    pub stand_in_symbol: Option<String>,
    /// When the outlook was asked for, as RFC 3339 UTC text.
    pub asked_at: String,
    /// When it was asked for, as the local civil date, YYYY-MM-DD.
    pub asked_on: String,
    /// The model that wrote the outlook.
    pub model: String,
    /// The three event probabilities, in horizon order.
    pub horizons: Vec<ProbabilityView>,
}

impl OutlookView {
    fn of(outlook: Outlook, scores: Vec<Option<HorizonScoreView>>) -> Self {
        Self {
            id: outlook.id,
            instrument_id: outlook.instrument_id,
            instrument_name: outlook.instrument_name,
            risks: outlook.risks,
            bull: outlook.bull,
            base: outlook.base,
            bear: outlook.bear,
            price: outlook.price,
            price_date: outlook.price_date,
            currency: outlook.currency,
            benchmark_name: outlook.benchmark_name,
            stand_in_symbol: outlook.stand_in_symbol,
            asked_at: outlook.asked_at,
            asked_on: outlook.asked_on,
            model: outlook.model,
            horizons: outlook
                .horizons
                .into_iter()
                .zip(scores)
                .map(|(horizon, score)| ProbabilityView {
                    years: horizon.years,
                    positive: horizon.positive,
                    beats_benchmark: horizon.beats_benchmark,
                    falls_20: horizon.falls_20,
                    score,
                })
                .collect(),
        }
    }
}

/// `POST /api/portfolios/{portfolio_id}/instruments/{instrument_id}/outlook`:
/// asks the model for an outlook now. At most one per instrument and local day.
async fn ask(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
    PathParam(params): PathParam<OutlookParams>,
) -> ApiResult<(StatusCode, Json<OutlookView>)> {
    let portfolio = &access.0.portfolio;
    let instrument = instruments::get(&state.pool, params.instrument_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let Some(price) = prices::latest(&state.pool, instrument.id).await? else {
        return Err(ApiError::conflict(
            "outlook_no_price",
            "the instrument has no price to explain yet",
        ));
    };
    // One outlook at a time: a second press for the same instrument waits for
    // the first to store, then sees the day slot taken. The day is read inside
    // the lock so the slot and the stored date agree across midnight.
    let _run = state.outlook_runs.lock().await;
    let now = state.clock.now();
    let today = now.to_zoned_datetime(state.timezone.clone()).date();
    let asked_on = today.to_string();
    if outlooks::on_day(&state.pool, portfolio.id, instrument.id, &asked_on)
        .await?
        .is_some()
    {
        return Err(ApiError::conflict(
            "outlook_exists",
            "this instrument already has an outlook today",
        ));
    }
    let figures = odds::figures(&state, portfolio, &instrument, today).await?;
    let Some((benchmark_id, benchmark)) = figures.benchmark.clone() else {
        return Err(ApiError::conflict(
            "outlook_no_benchmark",
            "the portfolio has no priced benchmark to compare against",
        ));
    };
    // An outlook on the benchmark measures its beat share against itself.
    if instrument.id == benchmark_id {
        return Err(ApiError::conflict(
            "outlook_benchmark",
            "this instrument is the portfolio's benchmark",
        ));
    }
    let request = prompt(
        &state,
        &instrument,
        &price,
        &benchmark,
        &figures,
        session.user.id,
    )
    .await?;
    let (reading, model) = ask_model(&state, &request, session.user.id).await?;
    let horizons = horizons(&figures, &reading.horizons);
    let new = outlooks::NewOutlook {
        portfolio_id: portfolio.id,
        instrument_id: instrument.id,
        user_id: Some(session.user.id),
        risks: reading.risks,
        bull: reading.bull,
        base: reading.base,
        bear: reading.bear,
        price: decimal::to_text(price.close),
        price_date: price.date.to_string(),
        currency: price.currency,
        benchmark_instrument_id: benchmark_id,
        benchmark_price: decimal::to_text(benchmark.close),
        benchmark_price_date: benchmark.date.to_string(),
        benchmark_currency: benchmark.currency,
        stand_in_symbol: figures.stand_in.clone(),
        asked_at: time::to_text(now),
        asked_on,
        model,
        horizons,
    };
    let Some(outlook) = outlooks::insert(&state.pool, &new).await? else {
        return Err(ApiError::conflict(
            "outlook_exists",
            "this instrument already has an outlook today",
        ));
    };
    // A fresh outlook's horizons cannot have passed, so the write answers
    // unscored and the read does the work.
    let scores = vec![None; outlook.horizons.len()];
    let detail = serde_json::json!({
        "instrument": outlook.instrument_name,
        "horizons": outlook.horizons.len(),
    })
    .to_string();
    record_audit(
        &state,
        audit::Entry {
            user_id: Some(session.user.id),
            action: "outlook.create",
            target: Some(&portfolio.name),
            detail: Some(&detail),
        },
    )
    .await;
    crate::alerts::outlook::raise_for(&state, portfolio, &outlook).await;
    Ok((StatusCode::CREATED, Json(OutlookView::of(outlook, scores))))
}

/// `GET /api/portfolios/{portfolio_id}/instruments/{instrument_id}/outlook`:
/// the instrument's newest stored outlook.
async fn latest(
    State(state): State<AppState>,
    access: PortfolioAccess,
    PathParam(params): PathParam<OutlookParams>,
) -> ApiResult<Json<OutlookView>> {
    let portfolio = &access.0.portfolio;
    let Some(outlook) = outlooks::latest(&state.pool, portfolio.id, params.instrument_id).await?
    else {
        return Err(ApiError::not_found());
    };
    let today = odds::today(&state);
    let scores = scored(&state, portfolio, &outlook, today).await?;
    Ok(Json(OutlookView::of(outlook, scores)))
}

/// The prompt one outlook asks with.
async fn prompt(
    state: &AppState,
    instrument: &instruments::Instrument,
    price: &Price,
    benchmark: &Price,
    figures: &odds::Figures,
    user_id: i64,
) -> ApiResult<ChatRequest> {
    let items = news::for_instruments(&state.pool, &[instrument.id], NEWS_ITEMS).await?;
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
    let price_date = price.date.to_string();
    let benchmark_date = benchmark.date.to_string();
    let horizons: Vec<HorizonFacts> = figures
        .facts
        .iter()
        .map(|(odds, source)| HorizonFacts {
            years: odds.years,
            periods: odds.periods,
            positive_percent: odds.positive_percent,
            beat_percent: odds.beat.map(|share| share.percent),
            beat_periods: odds.beat.map(|share| share.periods),
            fell_percent: odds.fell_percent,
            best_percent: odds.best_percent,
            median_percent: odds.median_percent,
            worst_percent: odds.worst_percent,
            stand_in: (*source == odds::OddsSource::StandIn)
                .then_some(figures.stand_in.as_deref())
                .flatten(),
        })
        .collect();
    let facts = OutlookFacts {
        name: &instrument.name,
        currency: &price.currency,
        price: price.close,
        price_date: &price_date,
        benchmark_name: figures.view.benchmark.as_deref().unwrap_or("unknown"),
        benchmark_price_date: &benchmark_date,
        horizons: &horizons,
    };
    Ok(ChatRequest {
        system: Some(saffron_ai::outlook::OUTLOOK_SYSTEM.to_owned()),
        session: None,
        messages: vec![Message::user(outlook_message(&facts, &news, privacy))],
        tools: Vec::new(),
        max_tokens: ai::reply_budget(state, ai::Job::Outlook).await?,
        web_search: false,
    })
}

/// The prompt's horizons paired with the snapshot of what they carried, so the
/// stored outlook keeps the facts the model was given.
fn horizons(figures: &odds::Figures, chances: &[reading::Probability]) -> Vec<Horizon> {
    figures
        .facts
        .iter()
        .zip(chances)
        .map(|((odds, source), chance)| Horizon {
            years: chance.years,
            periods: odds.periods,
            positive_percent: decimal::to_text(odds.positive_percent),
            beat_percent: odds.beat.map(|share| decimal::to_text(share.percent)),
            beat_periods: odds.beat.map(|share| share.periods),
            fell_percent: decimal::to_text(odds.fell_percent),
            best_percent: odds.best_percent.map(decimal::to_text),
            median_percent: odds.median_percent.map(decimal::to_text),
            worst_percent: odds.worst_percent.map(decimal::to_text),
            source: source.as_str().to_owned(),
            stand_in_symbol: (*source == odds::OddsSource::StandIn)
                .then(|| figures.stand_in.clone())
                .flatten(),
            positive: chance.positive,
            beats_benchmark: chance.beats_benchmark,
            falls_20: chance.falls_20,
        })
        .collect()
}

/// How an outlook may search when the administrator's switch is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Search {
    /// No search: the switch is off or there is nothing to search with.
    None,
    /// The provider's own web search tool.
    Native,
    /// Exa through the shared search loop, for a provider without one.
    Exa,
}

/// The search route for an outlook: the administrator's switch, then the
/// provider's own tool when it has one, else Exa when a key is set.
async fn search_route(state: &AppState) -> ApiResult<Search> {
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
const fn search_choice(native: bool, exa: bool) -> Search {
    if native {
        Search::Native
    } else if exa {
        Search::Exa
    } else {
        Search::None
    }
}

/// Asks once, then once more when the answer is unreadable, and drops it when
/// the second answer is unreadable too.
async fn ask_model(
    state: &AppState,
    request: &ChatRequest,
    user_id: i64,
) -> ApiResult<(reading::Reading, String)> {
    let route = search_route(state).await?;
    let mut last = String::new();
    for attempt in 0..2 {
        // The retry spends no more searches: the budget belongs to the outlook.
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
        "outlook_unreadable",
        "the model did not answer with a readable outlook",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_search_route_prefers_the_providers_own_tool() {
        assert_eq!(search_choice(true, true), Search::Native);
        assert_eq!(search_choice(true, false), Search::Native);
        assert_eq!(search_choice(false, true), Search::Exa);
        assert_eq!(search_choice(false, false), Search::None);
    }
}
