//! The fact sheet one call prompt carries, and the price windows the track
//! record scores from.

use std::collections::{BTreeMap, BTreeSet};

use jiff::{ToSpan, civil::Date};
use rust_decimal::Decimal;
use saffron_ai::{
    ChatRequest, Message,
    call::{BenchmarkFacts, CallFacts},
    prompt::{HoldingLine, NewsReading},
};
use saffron_db::{
    calls, decimal,
    fx::{self, Day},
    instruments, news,
    portfolios::Portfolio,
    prices::{self, Price},
};

use crate::{ai, error::ApiResult, state::AppState};

use super::{LOOKBACK_MONTHS, NEWS_ITEMS};

/// The prompt one call asks with.
#[allow(clippy::too_many_arguments)]
pub(super) async fn fact_sheet(
    state: &AppState,
    portfolio: &Portfolio,
    instrument: &instruments::Instrument,
    price: &Price,
    benchmark_id: i64,
    benchmark: &Price,
    user_id: i64,
) -> ApiResult<ChatRequest> {
    let holdings = held_lines(state, portfolio).await?;
    let held = holdings.get(&instrument.id).cloned();
    let mut lines: Vec<HoldingLine> = holdings.into_values().collect();
    lines.sort_by(|a, b| a.name.cmp(&b.name));
    let news_items = news::for_instruments(&state.pool, &[instrument.id], NEWS_ITEMS).await?;
    let news_items: Vec<NewsReading<'_>> = news_items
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
    let (month, quarter, year) = changes(state, instrument.id, price).await?;
    let facts = CallFacts {
        name: &instrument.name,
        currency: &price.currency,
        price: price.close,
        price_date: &price_date,
        change_1m: month,
        change_3m: quarter,
        change_1y: year,
    };
    let benchmark_name = instrument_name(state, benchmark_id).await?;
    let benchmark_date = benchmark.date.to_string();
    let (b_month, b_quarter, b_year) = changes(state, benchmark_id, benchmark).await?;
    let benchmark_facts = BenchmarkFacts {
        name: &benchmark_name,
        price_date: &benchmark_date,
        change_1m: b_month,
        change_3m: b_quarter,
        change_1y: b_year,
    };
    Ok(ChatRequest {
        system: Some(saffron_ai::call::CALL_SYSTEM.to_owned()),
        session: None,
        messages: vec![Message::user(saffron_ai::call::call_message(
            &facts,
            Some(&benchmark_facts),
            &news_items,
            &lines,
            held.as_ref(),
            privacy,
            &portfolio.base_currency,
        ))],
        tools: Vec::new(),
        max_tokens: ai::reply_budget(state, ai::Job::Call).await?,
        web_search: false,
    })
}

/// The instrument's name, or its id as text when it vanished.
pub(super) async fn instrument_name(state: &AppState, instrument_id: i64) -> ApiResult<String> {
    Ok(instruments::get(&state.pool, instrument_id)
        .await?
        .map_or_else(|| instrument_id.to_string(), |instrument| instrument.name))
}

/// The portfolio's holdings, keyed by instrument, for the prompt's portfolio
/// block and the target's held status.
async fn held_lines(
    state: &AppState,
    portfolio: &Portfolio,
) -> ApiResult<BTreeMap<i64, HoldingLine>> {
    crate::positions::holding_lines(state, portfolio).await
}

/// The instrument's changes over the last 1, 3, and 12 months, in percent, read
/// from one history window; a period with no price that close is `None`.
async fn changes(
    state: &AppState,
    instrument_id: i64,
    base: &Price,
) -> ApiResult<(Option<Decimal>, Option<Decimal>, Option<Decimal>)> {
    let from = base
        .date
        .checked_sub(LOOKBACK_MONTHS.months())
        .unwrap_or(base.date);
    let points = prices::history(&state.pool, instrument_id, from).await?;
    let over = |months: i64| {
        let target = base.date.checked_sub(months.months()).ok()?;
        let point = super::score::point_at(&points, target)?;
        super::score::percent(base.close, point.close)
    };
    Ok((over(1), over(3), over(12)))
}

/// The price histories and FX days a track record reads from, in the
/// portfolio's base currency.
pub(super) struct Windows {
    /// Each instrument's closes, oldest first.
    pub prices: BTreeMap<i64, Vec<Price>>,
    /// The ECB days, oldest first, for converting a close to the base currency.
    pub days: Vec<(Date, Day)>,
    /// The portfolio's base currency.
    pub base: String,
}

/// The window of prices and FX rates every call in `calls` can be scored from.
/// The window starts at the oldest date any call or its prices mention.
pub(super) async fn windows(
    state: &AppState,
    calls: &[calls::Call],
    base: &str,
    today: Date,
) -> ApiResult<Windows> {
    let mut ids: BTreeSet<i64> = BTreeSet::new();
    let mut from = Date::MAX;
    for call in calls {
        ids.insert(call.instrument_id);
        ids.insert(call.benchmark_instrument_id);
        for day in [
            &call.called_on,
            &call.price_date,
            &call.benchmark_price_date,
        ] {
            if let Ok(day) = day.parse::<Date>() {
                from = from.min(day);
            }
        }
    }
    let from = if calls.is_empty() { today } else { from };
    let ids: Vec<i64> = ids.into_iter().collect();
    let mut prices: BTreeMap<i64, Vec<Price>> = BTreeMap::new();
    for id in &ids {
        prices.insert(*id, Vec::new());
    }
    for point in prices::between(&state.pool, &ids, from, today).await? {
        prices.entry(point.instrument_id).or_default().push(point);
    }
    let days = fx::between_with_prior(&state.pool, from, today).await?;
    Ok(Windows {
        prices,
        days,
        base: base.to_owned(),
    })
}

/// The two base prices a call is measured from, in the base currency.
pub(super) fn base_of(call: &calls::Call, windows: &Windows) -> Option<super::score::Base> {
    let price = decimal::from_text(&call.price).ok()?;
    let benchmark = decimal::from_text(&call.benchmark_price).ok()?;
    let instrument = if call.currency == windows.base {
        price
    } else {
        let day = fx::day_at(&windows.days, call.price_date.parse().ok()?)?;
        fx::convert_with(day, price, &call.currency, &windows.base)?
    };
    let benchmark = if call.benchmark_currency == windows.base {
        benchmark
    } else {
        let day = fx::day_at(&windows.days, call.benchmark_price_date.parse().ok()?)?;
        fx::convert_with(day, benchmark, &call.benchmark_currency, &windows.base)?
    };
    Some(super::score::Base {
        instrument,
        benchmark,
    })
}

/// `points` with each close converted to the base currency; a point whose rate
/// is missing is dropped, so a wrong return is never computed.
pub(super) fn converted(points: &[Price], windows: &Windows) -> Vec<Price> {
    points
        .iter()
        .filter_map(|point| {
            if point.currency == windows.base {
                return Some(point.clone());
            }
            let day = fx::day_at(&windows.days, point.date)?;
            let close = fx::convert_with(day, point.close, &point.currency, &windows.base)?;
            Some(Price {
                close,
                currency: windows.base.clone(),
                ..point.clone()
            })
        })
        .collect()
}
