//! Company announcements from Nasdaq's CNS endpoint.
//!
//! The endpoint answers per market, so one request covers every held instrument on
//! that market. An announcement names its issuer before the colon of the headline;
//! the result's own `market` field is checked, because the endpoint silently ignores
//! a market it does not know.

use std::collections::BTreeMap;

use axum::http::StatusCode;
use jiff::Timestamp;
use saffron_db::{
    news::{self, NewItem},
    time,
};
use serde_json::Value;

use crate::{
    error::{ApiError, ApiResult},
    state::AppState,
};

use super::{HeldInstrument, Outcome, mapping};

/// The value of `news.source` for these items.
pub const SOURCE: &str = "nasdaq";
/// Most notices one market request asks for.
const LIMIT: i64 = 200;

/// The CNS market name for an exchange; only the names confirmed to answer stay.
fn market(exchange: &str) -> Option<&'static str> {
    match exchange.to_ascii_lowercase().as_str() {
        "helsinki" => Some("NASDAQ OMX Helsinki Oy"),
        "copenhagen" => Some("NASDAQ OMX Copenhagen A/S"),
        _ => None,
    }
}

/// The instrument's aliases, one canonical token sequence each.
fn aliases(instrument: &HeldInstrument) -> Vec<Vec<String>> {
    let mut aliases = vec![mapping::canonical(&instrument.name)];
    let from_symbol = mapping::canonical(instrument.symbol.split('.').next().unwrap_or(""));
    if !from_symbol.is_empty() && !aliases.contains(&from_symbol) {
        aliases.push(from_symbol);
    }
    aliases
}

/// Fetches the notices of every market a held instrument trades on.
pub async fn fetch(
    state: &AppState,
    held: &[HeldInstrument],
    now: Timestamp,
) -> ApiResult<Outcome> {
    let mut by_market: BTreeMap<&'static str, Vec<&HeldInstrument>> = BTreeMap::new();
    for instrument in held {
        for exchange in &instrument.markets {
            if let Some(market) = market(exchange) {
                by_market.entry(market).or_default().push(instrument);
            }
        }
    }
    let mut outcome = Outcome {
        stored: 0,
        ok: true,
    };
    for (market, instruments) in by_market {
        match fetch_market(state, market, &instruments, now).await {
            Ok(count) => outcome.stored += count,
            // One market's failure must not stop the others; the tick audits it.
            Err(error) => {
                outcome.ok = false;
                tracing::warn!(%error, market, "the Nasdaq news fetch failed");
            }
        }
    }
    Ok(outcome)
}

async fn fetch_market(
    state: &AppState,
    market: &str,
    instruments: &[&HeldInstrument],
    now: Timestamp,
) -> ApiResult<usize> {
    let today = now.to_zoned_datetime(state.timezone.clone()).date();
    let from = today.yesterday().unwrap_or(today);
    let items = query(state, market, &from.to_string(), &today.to_string()).await?;
    let seen_at = time::to_text(now);
    let mut stored = 0;
    for entry in &items {
        if store_entry(state, entry, market, instruments, &seen_at).await? {
            stored += 1;
        }
    }
    Ok(stored)
}

/// The notices of `market` between two `YYYY-MM-DD` days.
async fn query(state: &AppState, market: &str, from: &str, to: &str) -> ApiResult<Vec<Value>> {
    let limit = LIMIT.to_string();
    let http = super::http()?;
    let response = http
        .get(state.news.nasdaq.clone())
        .query(&[
            ("countResults", "true"),
            ("globalGroup", "exchangeNotice"),
            ("displayLanguage", "en"),
            ("timeZone", "UTC"),
            ("dateMask", "yyyy-MM-dd HH:mm:ss"),
            ("limit", &limit),
            ("start", "0"),
            ("dir", "DESC"),
            ("market", market),
            ("fromDate", from),
            ("toDate", to),
        ])
        .send()
        .await
        .map_err(|error| {
            ApiError::new(
                StatusCode::BAD_GATEWAY,
                "news_unavailable",
                format!("the Nasdaq news server could not be reached: {error}"),
            )
        })?;
    if !response.status().is_success() {
        return Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "news_unavailable",
            format!("the Nasdaq news server answered {}", response.status()),
        ));
    }
    let body: Value = response.json().await.map_err(|error| {
        ApiError::new(
            StatusCode::BAD_GATEWAY,
            "news_unavailable",
            format!("the Nasdaq news reply is not JSON: {error}"),
        )
    })?;
    Ok(body
        .pointer("/results/item")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default())
}

/// Stores one notice and links every matching held instrument; true when it was new.
async fn store_entry(
    state: &AppState,
    entry: &Value,
    market: &str,
    instruments: &[&HeldInstrument],
    seen_at: &str,
) -> ApiResult<bool> {
    // An unknown market answers with every market's notices; keep only ours.
    if entry.get("market").and_then(Value::as_str) != Some(market) {
        return Ok(false);
    }
    let Some(headline) = entry.get("headline").and_then(Value::as_str) else {
        return Ok(false);
    };
    let Some(issuer) = mapping::issuer(headline) else {
        return Ok(false);
    };
    let Some(url) = entry.get("messageUrl").and_then(Value::as_str) else {
        return Ok(false);
    };
    let Some(published) = entry
        .get("published")
        .and_then(Value::as_str)
        .and_then(timestamp)
    else {
        return Ok(false);
    };
    let new = NewItem {
        source: SOURCE.to_owned(),
        source_id: entry
            .get("disclosureId")
            .and_then(Value::as_i64)
            .map(|id| id.to_string()),
        url: url.to_owned(),
        title: headline.to_owned(),
        summary: None,
        category: entry
            .get("cnsCategory")
            .and_then(Value::as_str)
            .map(str::to_owned),
        publisher: None,
        published_at: time::to_text(published),
        published_day: published
            .to_zoned_datetime(state.timezone.clone())
            .date()
            .to_string(),
    };
    let mut created = false;
    for instrument in instruments {
        if !aliases(instrument)
            .iter()
            .any(|alias| mapping::names(alias, &issuer))
        {
            continue;
        }
        let (id, stored) = news::store(&state.pool, &new, seen_at).await?;
        news::link(&state.pool, id, instrument.id).await?;
        created |= stored;
    }
    Ok(created)
}

/// The source's `YYYY-MM-DD HH:MM:SS` UTC text as a timestamp.
fn timestamp(text: &str) -> Option<Timestamp> {
    let civil: jiff::civil::DateTime = text.parse().ok()?;
    jiff::tz::TimeZone::UTC.to_timestamp(civil).ok()
}
