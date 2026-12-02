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

/// How many pages one market asks for at most; a week of notices never reaches
/// this, so a run that does stops rather than paging forever.
const MAX_PAGES: usize = 10;

/// How many days of missed notices one run asks for at most.
const CATCH_UP_DAYS: i64 = 7;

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
        truncated: false,
    };
    for (market, instruments) in by_market {
        let mut market_stored = 0;
        match fetch_market(state, market, &instruments, now, &mut market_stored).await {
            Ok(truncated) => {
                outcome.stored += market_stored;
                outcome.truncated |= truncated;
            }
            // One market's failure must not stop the others; the tick audits it,
            // and the notices the run did store are still counted.
            Err(error) => {
                outcome.stored += market_stored;
                outcome.ok = false;
                tracing::warn!(%error, market, "the Nasdaq news fetch failed");
            }
        }
    }
    Ok(outcome)
}

/// Fetches one market's notices into `stored`; true when the page cap ran out.
async fn fetch_market(
    state: &AppState,
    market: &str,
    instruments: &[&HeldInstrument],
    now: Timestamp,
    stored: &mut usize,
) -> ApiResult<bool> {
    let today = now.to_zoned_datetime(state.timezone.clone()).date();
    let from = since(state, today).await?;
    let seen_at = time::to_text(now);
    for page in 0..MAX_PAGES {
        let start = i64::try_from(page).unwrap_or(0) * LIMIT;
        let items = query(state, market, &from.to_string(), &today.to_string(), start).await?;
        for entry in &items {
            if store_entry(state, entry, market, instruments, &seen_at).await? {
                *stored += 1;
            }
        }
        // The reply is newest first, so a short page means the window is read out.
        if i64::try_from(items.len()).unwrap_or(i64::MAX) < LIMIT {
            return Ok(false);
        }
    }
    // Giving up here keeps the day from freezing: the run that follows starts
    // from the day this one writes, even though the oldest notices were lost.
    tracing::warn!(
        market,
        pages = MAX_PAGES,
        "the Nasdaq window is deeper than its pages; the older notices are skipped"
    );
    Ok(true)
}

/// The first day a run asks for: yesterday, or the day of the last run that
/// reached every market, so a gap of a few days is caught up in one request.
async fn since(state: &AppState, today: jiff::civil::Date) -> ApiResult<jiff::civil::Date> {
    let yesterday = today.yesterday().unwrap_or(today);
    let Some(day) = saffron_db::settings::get(&state.pool, super::NASDAQ_ON).await? else {
        return Ok(yesterday);
    };
    let Ok(last) = day.parse::<jiff::civil::Date>() else {
        return Ok(yesterday);
    };
    Ok(catch_up(today, last))
}

/// The first day a catch-up asks for.
///
/// The last successful run's whole day is asked for again, because that run may
/// have reached only part of it; the dedupe drops what was already stored. A
/// long outage must not ask for months of notices in one query.
fn catch_up(today: jiff::civil::Date, last: jiff::civil::Date) -> jiff::civil::Date {
    let yesterday = today.yesterday().unwrap_or(today);
    let earliest = today
        .checked_sub(jiff::Span::new().days(CATCH_UP_DAYS))
        .unwrap_or(today);
    last.min(yesterday).max(earliest)
}

/// The notices of `market` between two `YYYY-MM-DD` days, from `start` on.
async fn query(
    state: &AppState,
    market: &str,
    from: &str,
    to: &str,
    start: i64,
) -> ApiResult<Vec<Value>> {
    let limit = LIMIT.to_string();
    let start = start.to_string();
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
            ("start", &start),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_confirmed_market_names_are_used() {
        assert_eq!(market("Helsinki"), Some("NASDAQ OMX Helsinki Oy"));
        assert_eq!(market("copenhagen"), Some("NASDAQ OMX Copenhagen A/S"));
        assert_eq!(market("Stockholm"), None);
        assert_eq!(market(""), None);
    }

    #[test]
    fn the_catch_up_starts_at_the_last_runs_own_day() {
        let today = "2026-11-25".parse().expect("a date");
        // The last run may have read its day only in part, so that day is asked
        // for again; the dedupe drops what was already stored.
        let last = "2026-11-24".parse().expect("a date");
        assert_eq!(catch_up(today, last).to_string(), "2026-11-24");
        // A gap asks from the last day itself, not the day after it.
        let last = "2026-11-20".parse().expect("a date");
        assert_eq!(catch_up(today, last).to_string(), "2026-11-20");
        // A run today means yesterday is still the newest day to ask for.
        let last = "2026-11-25".parse().expect("a date");
        assert_eq!(catch_up(today, last).to_string(), "2026-11-24");
        // A long outage stops at the cap.
        let last = "2026-10-01".parse().expect("a date");
        assert_eq!(catch_up(today, last).to_string(), "2026-11-18");
    }
}
