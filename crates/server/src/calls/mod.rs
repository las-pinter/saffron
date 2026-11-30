//! AI investment calls: one model verdict per instrument on request, frozen with
//! the prices it saw, and the track record that scores it against the benchmark.

mod facts;
mod reading;
mod score;
mod view;

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use saffron_ai::ChatRequest;
use saffron_db::{
    audit, calls, decimal, instruments,
    portfolios::Portfolio,
    prices::{self, Price},
    time,
};
use serde::Deserialize;

use crate::{
    ai::{self, Call as AiCall, complete},
    auth::extract::CurrentUser,
    error::{ApiError, ApiResult},
    portfolios::guard::PortfolioAccess,
    request::PathParam,
    state::AppState,
    users::record_audit,
};

use facts::{base_of, benchmark_of, converted, fact_sheet, windows};
use reading::parse;
use score::calibration;
pub use view::{BandView, CallView, ScoreView, TrackView};

/// What a call request is logged under.
pub const PURPOSE: &str = "call";
/// How many news items the fact sheet carries.
const NEWS_ITEMS: i64 = 5;
/// The answer length one call may take.
const MAX_TOKENS: u32 = 500;
/// How many calls a track record lists; calibration still reads every call.
const TRACK_LIMIT: i64 = 200;
/// How many months of history a change lookup may reach back.
const LOOKBACK_MONTHS: i64 = 13;

/// The routes about calls, nested at `/portfolios/{portfolio_id}`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/instruments/{instrument_id}/call", post(make))
        .route("/calls", get(track_record))
}

/// The path parameters of the call route.
#[derive(Debug, Deserialize)]
struct CallParams {
    instrument_id: i64,
}

/// `POST /api/portfolios/{portfolio_id}/instruments/{instrument_id}/call`: asks
/// the model for a call now. At most one call per instrument and local day.
async fn make(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
    PathParam(params): PathParam<CallParams>,
) -> ApiResult<(StatusCode, Json<CallView>)> {
    let portfolio = &access.0.portfolio;
    let instrument_id = params.instrument_id;
    let Some(instrument) = instruments::get(&state.pool, instrument_id).await? else {
        return Err(ApiError::not_found());
    };
    let Some(price) = prices::latest(&state.pool, instrument_id).await? else {
        return Err(ApiError::conflict(
            "call_no_price",
            "the instrument has no price to judge yet",
        ));
    };
    let Some((benchmark_id, benchmark)) = benchmark_of(&state, portfolio).await? else {
        return Err(ApiError::conflict(
            "call_no_benchmark",
            "the portfolio has no priced benchmark to score against",
        ));
    };
    // A call on the benchmark itself can never be right against it, and would
    // only pollute the calibration.
    if instrument_id == benchmark_id {
        return Err(ApiError::conflict(
            "call_benchmark",
            "this instrument is the portfolio's benchmark",
        ));
    }
    // One call at a time: a second press for the same instrument waits for the
    // first to store, then sees the day slot taken.
    let _run = state.call_runs.lock().await;
    let now = state.clock.now();
    let called_at = time::to_text(now);
    let called_on = now
        .to_zoned_datetime(state.timezone.clone())
        .date()
        .to_string();
    // Refuse a repeat before spending: the unique constraint stays the backstop
    // for two requests that race.
    if calls::on_day(&state.pool, portfolio.id, instrument_id, &called_on)
        .await?
        .is_some()
    {
        return Err(ApiError::conflict(
            "call_exists",
            "this instrument already has a call today",
        ));
    }
    let request = fact_sheet(
        &state,
        portfolio,
        &instrument,
        &price,
        benchmark_id,
        &benchmark,
        session.user.id,
    )
    .await?;
    let (reading, model) = ask(&state, &request, session.user.id).await?;
    let new = new_call(
        portfolio,
        instrument_id,
        price,
        benchmark_id,
        benchmark,
        reading,
        model,
        session.user.id,
        called_at,
        called_on,
    );
    let Some(call) = calls::insert(&state.pool, &new).await? else {
        return Err(ApiError::conflict(
            "call_exists",
            "this instrument already has a call today",
        ));
    };
    let detail = serde_json::json!({
        "instrument": call.instrument_name,
        "call": call.direction.as_str(),
    })
    .to_string();
    record_audit(
        &state,
        audit::Entry {
            user_id: Some(session.user.id),
            action: "call.create",
            target: Some(&portfolio.name),
            detail: Some(&detail),
        },
    )
    .await;
    Ok((StatusCode::CREATED, Json(CallView::of(call, &[]))))
}

/// The row a finished reading stores.
#[allow(clippy::too_many_arguments)]
fn new_call(
    portfolio: &Portfolio,
    instrument_id: i64,
    price: Price,
    benchmark_id: i64,
    benchmark: Price,
    reading: reading::Reading,
    model: String,
    user_id: i64,
    called_at: String,
    called_on: String,
) -> calls::NewCall {
    calls::NewCall {
        portfolio_id: portfolio.id,
        instrument_id,
        user_id: Some(user_id),
        direction: reading.direction,
        confidence: reading.confidence,
        reasons: reading.reasons,
        invalidation: reading.invalidation,
        data_used: reading.data_used,
        price: decimal::to_text(price.close),
        price_date: price.date.to_string(),
        currency: price.currency,
        benchmark_instrument_id: benchmark_id,
        benchmark_price: decimal::to_text(benchmark.close),
        benchmark_price_date: benchmark.date.to_string(),
        benchmark_currency: benchmark.currency,
        called_at,
        called_on,
        model,
    }
}

/// `GET /api/portfolios/{portfolio_id}/calls`: the track record, each call with
/// its scores and the hit rate per confidence band.
pub async fn track_record(
    State(state): State<AppState>,
    access: PortfolioAccess,
) -> ApiResult<Json<TrackView>> {
    let portfolio = &access.0.portfolio;
    // Calibration reads every call; only the listing is capped.
    let calls = calls::for_portfolio(&state.pool, portfolio.id, i64::MAX).await?;
    let today = state
        .clock
        .now()
        .to_zoned_datetime(state.timezone.clone())
        .date();
    let windows = windows(&state, &calls, &portfolio.base_currency, today).await?;
    // Convert each instrument's history once, not once per call and side.
    let series: std::collections::BTreeMap<i64, Vec<Price>> = windows
        .prices
        .iter()
        .map(|(id, points)| (*id, converted(points, &windows)))
        .collect();
    let empty: Vec<Price> = Vec::new();
    let mut rows = Vec::with_capacity(calls.len());
    for call in calls {
        let instrument = series.get(&call.instrument_id).unwrap_or(&empty);
        let benchmark = series.get(&call.benchmark_instrument_id).unwrap_or(&empty);
        let scored = base_of(&call, &windows).map_or_else(Vec::new, |base| {
            score::scores(&call, base, instrument, benchmark, today)
        });
        rows.push((call, scored));
    }
    let bands = calibration(&rows);
    let shown = rows
        .len()
        .min(usize::try_from(TRACK_LIMIT).unwrap_or(usize::MAX));
    let calls = rows
        .iter()
        .take(shown)
        .map(|(call, scored)| CallView::of(call.clone(), scored))
        .collect();
    Ok(Json(TrackView {
        calls,
        calibration: bands.into_iter().map(BandView::of).collect(),
    }))
}

/// Asks the model for a call, twice at most: an answer that does not parse is
/// asked again once, then dropped and logged as such.
async fn ask(
    state: &AppState,
    request: &ChatRequest,
    user_id: i64,
) -> ApiResult<(reading::Reading, String)> {
    let mut last = String::new();
    for _ in 0..2 {
        let reply = complete(
            state,
            AiCall {
                user_id: Some(user_id),
                purpose: PURPOSE,
                request: request.clone(),
            },
        )
        .await?;
        if let Some(reading) = parse(&reply.text) {
            return Ok((reading, reply.model));
        }
        last = reply.model;
    }
    ai::note_unreadable(state, Some(user_id), PURPOSE, &last).await?;
    Err(ApiError::new(
        StatusCode::BAD_GATEWAY,
        "call_unreadable",
        "the model did not answer with a readable call",
    ))
}
