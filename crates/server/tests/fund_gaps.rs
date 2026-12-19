//! The days a fund has no price for between two it has, filled from FT.
//!
//! FT's recorded NAVs run from 2026-11-16 to 2026-11-25, the test clock's day.

mod common;

use axum::http::{Method, StatusCode};
use common::instrument_steps::{Market, market};
use jiff::{Timestamp, civil::Date};
use saffron_core::instrument::InstrumentKind;
use saffron_db::{
    instruments::{self, NewInstrument, NewListing},
    prices::{self, Price},
};
use serde_json::json;

const ISIN: &str = "FI4000315700";

fn day(text: &str) -> Date {
    text.parse().expect("date")
}

/// A fund FT lists and Yahoo has no price for, with the FT switch as given.
async fn fund(market: &Market, provider: &str, currency: &str, ft: bool) -> i64 {
    instrument(market, InstrumentKind::Fund, provider, currency, ft).await
}

/// An instrument of `kind` with the ISIN of a fund FT lists.
async fn instrument(
    market: &Market,
    kind: InstrumentKind,
    provider: &str,
    currency: &str,
    ft: bool,
) -> i64 {
    let reply = market
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&market.admin)
        .json(json!({ "ft_fallback": ft }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    let new = NewInstrument {
        kind,
        name: "LEGACY",
        isin: Some(ISIN),
        currency,
    };
    let listing = NewListing {
        provider,
        symbol: "LEGACY",
        exchange: None,
        currency,
        timezone: None,
    };
    let now = "2026-11-25T12:00:00Z".parse().expect("timestamp");
    instruments::create(&market.app.state.pool, new, listing, now)
        .await
        .expect("the seeded instrument")
}

async fn store(market: &Market, id: i64, date: &str, close: &str, source: &str) {
    let at: Timestamp = format!("{date}T00:00:00Z").parse().expect("timestamp");
    let price = Price {
        instrument_id: id,
        date: day(date),
        close: close.parse().expect("decimal"),
        currency: "EUR".to_owned(),
        source: source.to_owned(),
        as_of: at,
        checked_at: at,
    };
    prices::record(&market.app.state.pool, &price)
        .await
        .expect("record");
}

/// Refreshes by hand, and returns how many past prices the answer counts.
async fn refresh(market: &Market) -> i64 {
    let reply = market
        .app
        .post("/api/prices/refresh")
        .cookie(&market.admin)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    reply.json()["history"].as_i64().expect("a count")
}

/// Each stored day as `MM-DD close source`, oldest first.
async fn stored(market: &Market, id: i64) -> Vec<String> {
    prices::history(&market.app.state.pool, id, day("2026-01-01"))
        .await
        .expect("history")
        .into_iter()
        .map(|price| {
            format!(
                "{} {} {}",
                price.date.strftime("%m-%d"),
                price.close,
                price.source
            )
        })
        .collect()
}

#[tokio::test]
async fn a_refresh_fills_the_days_between_two_prices() {
    let market = market().await;
    let id = fund(&market, "yahoo", "EUR", true).await;
    store(&market, id, "2026-11-17", "100", "yahoo").await;

    refresh(&market).await;

    assert_eq!(
        stored(&market, id).await,
        [
            "11-17 100 yahoo",
            "11-18 142.23 ft",
            "11-19 141.57 ft",
            "11-20 137.7 ft",
            "11-23 139.96 ft",
            "11-24 138.75 ft",
            "11-25 136.87 ft",
        ],
        "the stored day stays, and nothing older than it is added"
    );
}

#[tokio::test]
async fn the_filled_days_are_counted_as_history() {
    let market = market().await;
    let id = fund(&market, "op", "EUR", true).await;
    store(&market, id, "2026-11-18", "100", "op").await;
    store(&market, id, "2026-11-23", "101", "op").await;

    let counted = refresh(&market).await;

    assert_eq!(counted, 2);
}

#[tokio::test]
async fn a_stock_is_not_filled_from_ft() {
    let market = market().await;
    let id = instrument(&market, InstrumentKind::Stock, "yahoo", "EUR", true).await;
    store(&market, id, "2026-11-19", "100", "yahoo").await;
    store(&market, id, "2026-11-23", "101", "yahoo").await;

    refresh(&market).await;

    assert_eq!(
        stored(&market, id).await,
        ["11-19 100 yahoo", "11-23 101 yahoo"]
    );
}

#[tokio::test]
async fn a_stored_price_inside_the_gap_is_kept() {
    let market = market().await;
    let id = fund(&market, "yahoo", "EUR", true).await;
    store(&market, id, "2026-11-18", "100", "yahoo").await;
    store(&market, id, "2026-11-20", "1", "yahoo").await;

    refresh(&market).await;

    assert_eq!(
        stored(&market, id).await,
        [
            "11-18 100 yahoo",
            "11-19 141.57 ft",
            "11-20 1 yahoo",
            "11-23 139.96 ft",
            "11-24 138.75 ft",
            "11-25 136.87 ft",
        ]
    );
}

#[tokio::test]
async fn an_op_listed_fund_has_its_gap_filled_too() {
    let market = market().await;
    let id = fund(&market, "op", "EUR", true).await;
    store(&market, id, "2026-11-19", "100", "op").await;
    store(&market, id, "2026-11-23", "101", "op").await;

    refresh(&market).await;

    assert_eq!(
        stored(&market, id).await,
        ["11-19 100 op", "11-20 137.7 ft", "11-23 101 op"]
    );
}

#[tokio::test]
async fn a_gap_ft_cannot_fill_is_not_asked_for_again() {
    let market = market().await;
    let id = fund(&market, "op", "EUR", true).await;
    // FT's recorded NAVs start on the 16th, so the 13th stays missing.
    store(&market, id, "2026-11-12", "100", "op").await;
    store(&market, id, "2026-11-16", "101", "op").await;
    refresh(&market).await;
    let before = market.yahoo.ft_searches();

    refresh(&market).await;

    assert_eq!(market.yahoo.ft_searches(), before);
}

#[tokio::test]
async fn a_failed_gap_request_is_made_again() {
    let market = market().await;
    let id = fund(&market, "op", "EUR", true).await;
    store(&market, id, "2026-11-19", "100", "op").await;
    store(&market, id, "2026-11-23", "101", "op").await;
    market.yahoo.fail_with(StatusCode::INTERNAL_SERVER_ERROR);
    refresh(&market).await;
    market.yahoo.recover();

    refresh(&market).await;

    assert_eq!(stored(&market, id).await.len(), 3);
}

#[tokio::test]
async fn a_gap_stays_while_the_ft_switch_is_off() {
    let market = market().await;
    let id = fund(&market, "op", "EUR", false).await;
    store(&market, id, "2026-11-19", "100", "op").await;
    store(&market, id, "2026-11-23", "101", "op").await;

    refresh(&market).await;

    assert_eq!(stored(&market, id).await.len(), 2);
}

#[tokio::test]
async fn a_gap_takes_no_price_in_another_currency() {
    let market = market().await;
    let id = fund(&market, "op", "USD", true).await;
    store(&market, id, "2026-11-19", "100", "op").await;
    store(&market, id, "2026-11-23", "101", "op").await;

    refresh(&market).await;

    assert_eq!(stored(&market, id).await.len(), 2);
}
