//! The scheduled breakdown fetch over the real tick: FT's holdings page fills a
//! fund and an ETF, a hand entry is kept, and a failed fetch keeps the old rows.

mod common;

use axum::http::{Method, StatusCode};
use common::instrument_steps::{Market, market};
use saffron_core::instrument::InstrumentKind;
use saffron_db::{
    breakdown::{self, Dimension, Source, Weight},
    instruments::{self, NewInstrument, NewListing},
};
use serde_json::{Value, json};

/// A fund or ETF with `isin` and one Yahoo listing, as the app stores it.
async fn held_kind(market: &Market, kind: InstrumentKind, isin: &str, symbol: &str) -> i64 {
    let new = NewInstrument {
        kind,
        name: "OP-Suomi Indeksi B",
        isin: Some(isin),
        currency: "EUR",
    };
    let listing = NewListing {
        provider: "yahoo",
        symbol,
        exchange: None,
        currency: "EUR",
        timezone: None,
    };
    let now = "2026-11-25T12:00:00Z".parse().expect("timestamp");
    instruments::create(&market.app.state.pool, new, listing, now)
        .await
        .expect("the seeded instrument")
}

/// Turns the FT provider on, as the settings API does.
async fn enable_ft(market: &Market) {
    let reply = market
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&market.admin)
        .json(json!({ "ft_fallback": true }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());
}

/// Runs the scheduled tick, as the loop does once a minute.
async fn tick(market: &Market) {
    let reply = market
        .app
        .post("/api/prices/refresh")
        .cookie(&market.admin)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());
}

async fn breakdown(market: &Market, instrument: i64) -> Value {
    market
        .app
        .get(&format!("/api/instruments/{instrument}/breakdown"))
        .cookie(&market.admin)
        .send()
        .await
        .json()
}

async fn enter(market: &Market, instrument: i64, body: Value) -> StatusCode {
    market
        .app
        .call(
            Method::PUT,
            &format!("/api/instruments/{instrument}/breakdown"),
        )
        .cookie(&market.admin)
        .json(body)
        .send()
        .await
        .status
}

#[tokio::test]
async fn the_tick_fills_a_funds_breakdown_from_ft() {
    let market = market().await;
    enable_ft(&market).await;
    let instrument = held_kind(
        &market,
        InstrumentKind::Fund,
        "FI4000315700",
        "0P0001DHRJ.F",
    )
    .await;

    tick(&market).await;

    let view = breakdown(&market, instrument).await;
    assert_eq!(view["not_broken_down"], false);
    assert_eq!(view["regions"]["source"], "ft");
    assert_eq!(view["sectors"]["source"], "ft");
    assert_eq!(view["holdings"]["source"], "ft");
    assert_eq!(view["holdings"]["weights"][0]["key"], "Apple Inc.");
    assert_eq!(view["regions"]["as_of"], "2026-10-31");
    assert!(
        view["regions"]["weights"]
            .as_array()
            .expect("region weights")
            .iter()
            .any(|row| row["key"] == "north_america"),
        "{view}"
    );
    // A currency breakdown has no free source, so the fetch leaves it alone.
    assert_eq!(view["currencies"]["weights"], json!([]));
}

#[tokio::test]
async fn the_tick_fills_an_etf_through_its_own_path() {
    let market = market().await;
    let instrument = held_kind(&market, InstrumentKind::Etf, "IE00B4L5Y983", "IWDA.L").await;
    enable_ft(&market).await;

    tick(&market).await;

    let view = breakdown(&market, instrument).await;
    assert_eq!(view["regions"]["source"], "ft");
    assert_eq!(view["holdings"]["weights"][0]["key"], "Apple Inc.");
    assert_eq!(view["regions"]["as_of"], "2026-12-02");
}

#[tokio::test]
async fn a_hand_entered_dimension_survives_the_fetch() {
    let market = market().await;
    enable_ft(&market).await;
    let instrument = held_kind(
        &market,
        InstrumentKind::Fund,
        "FI4000315700",
        "0P0001DHRJ.F",
    )
    .await;
    assert_eq!(
        enter(
            &market,
            instrument,
            json!({ "sectors": [{"key": "financials", "weight": "100"}] }),
        )
        .await,
        StatusCode::OK
    );

    tick(&market).await;

    let view = breakdown(&market, instrument).await;
    // The hand sector list is kept whole, and the fetched sectors never land.
    assert_eq!(view["sectors"]["source"], "hand");
    assert_eq!(view["sectors"]["weights"].as_array().map(Vec::len), Some(1));
    assert_eq!(view["sectors"]["weights"][0]["key"], "financials");
    // The dimensions the hand entry did not name are fetched.
    assert_eq!(view["regions"]["source"], "ft");
    assert_eq!(view["holdings"]["source"], "ft");
}

#[tokio::test]
async fn a_failed_fetch_keeps_the_stored_weights() {
    let market = market().await;
    enable_ft(&market).await;
    let instrument = held_kind(
        &market,
        InstrumentKind::Fund,
        "FI4000315700",
        "0P0001DHRJ.F",
    )
    .await;
    tick(&market).await;
    let before = breakdown(&market, instrument).await;
    assert_eq!(before["regions"]["source"], "ft", "{before}");

    // A day later the attempt is due again, and this time FT refuses. The
    // attempt is aged rather than the clock, so the session stays signed in.
    sqlx::query("UPDATE breakdown_attempts SET attempted_at = ?")
        .bind(saffron_db::time::to_text(
            "2026-11-24T11:59:59Z"
                .parse::<jiff::Timestamp>()
                .expect("timestamp"),
        ))
        .execute(&market.app.state.pool)
        .await
        .expect("aged attempt");
    market.yahoo.fail_with(StatusCode::INTERNAL_SERVER_ERROR);
    tick(&market).await;
    // The second tick made an attempt: its mark moved to the test clock.
    let attempted = breakdown::last_attempt(&market.app.state.pool, instrument)
        .await
        .expect("the attempt");
    assert_eq!(
        attempted.map(|at| at.to_string()),
        Some("2026-11-25T12:00:00Z".to_owned()),
        "the failed fetch never ran"
    );

    let after = breakdown(&market, instrument).await;
    assert_eq!(after["regions"], before["regions"]);
    assert_eq!(after["sectors"], before["sectors"]);
    assert_eq!(after["holdings"], before["holdings"]);
}

#[tokio::test]
async fn a_second_fetch_replaces_the_first_instead_of_adding_to_it() {
    let market = market().await;
    let instrument = held_kind(
        &market,
        InstrumentKind::Fund,
        "FI4000315700",
        "0P0001DHRJ.F",
    )
    .await;
    let europe = [Weight {
        dimension: Dimension::Region,
        key: "europe".to_owned(),
        weight: "100".parse().expect("decimal"),
        source: Source::Ft,
        as_of: None,
    }];
    let technology = [Weight {
        dimension: Dimension::Sector,
        key: "technology".to_owned(),
        weight: "100".parse().expect("decimal"),
        source: Source::Ft,
        as_of: None,
    }];
    // The first fetch answers regions and sectors.
    breakdown::store_fetched(
        &market.app.state.pool,
        instrument,
        &[europe[0].clone(), technology[0].clone()],
    )
    .await
    .expect("the first fetch");
    // The second answers regions only: the sector list is gone from the page,
    // so its old rows go too.
    breakdown::store_fetched(&market.app.state.pool, instrument, &europe)
        .await
        .expect("the second fetch");

    let view = breakdown(&market, instrument).await;
    let regions = view["regions"]["weights"]
        .as_array()
        .expect("the region weights");
    assert_eq!(regions.len(), 1, "{view}");
    assert_eq!(regions[0]["key"], "europe");
    assert_eq!(view["sectors"]["weights"], json!([]), "{view}");
}

#[tokio::test]
async fn a_fuzzy_match_from_another_fund_stores_nothing() {
    let market = market().await;
    // FT's search answers this unknown ISIN with unrelated securities; none of
    // their summary pages carries it, so no breakdown is stored.
    let instrument = held_kind(
        &market,
        InstrumentKind::Fund,
        "FI4000261128",
        "0P0001DHRJ.F",
    )
    .await;
    enable_ft(&market).await;

    tick(&market).await;

    let view = breakdown(&market, instrument).await;
    assert_eq!(view["not_broken_down"], true, "{view}");
}

#[tokio::test]
async fn the_fetch_is_off_until_the_ft_switch_is_on() {
    let market = market().await;
    let instrument = held_kind(
        &market,
        InstrumentKind::Fund,
        "FI4000315700",
        "0P0001DHRJ.F",
    )
    .await;

    let asked = market.yahoo.holdings_requests();
    tick(&market).await;

    assert_eq!(
        market.yahoo.holdings_requests(),
        asked,
        "FT was asked with the switch off"
    );
    assert_eq!(
        breakdown(&market, instrument).await["not_broken_down"],
        true
    );
}

#[tokio::test]
async fn a_stock_with_an_isin_is_not_asked_for_a_breakdown() {
    let market = market().await;
    enable_ft(&market).await;
    let stock = held_kind(&market, InstrumentKind::Stock, "FI4000315700", "NOKIA.HE").await;

    let asked = market.yahoo.holdings_requests();
    tick(&market).await;

    assert_eq!(market.yahoo.holdings_requests(), asked, "a stock was asked");
    assert_eq!(breakdown(&market, stock).await["not_broken_down"], true);
}

#[tokio::test]
async fn a_hand_entered_currency_dimension_survives_the_fetch() {
    let market = market().await;
    enable_ft(&market).await;
    let instrument = held_kind(
        &market,
        InstrumentKind::Fund,
        "FI4000315700",
        "0P0001DHRJ.f",
    )
    .await;
    assert_eq!(
        enter(
            &market,
            instrument,
            json!({ "currencies": [{"key": "USD", "weight": "100"}] }),
        )
        .await,
        StatusCode::OK
    );

    tick(&market).await;

    let view = breakdown(&market, instrument).await;
    assert_eq!(view["currencies"]["source"], "hand", "{view}");
    assert_eq!(view["regions"]["source"], "ft", "{view}");
}

#[tokio::test]
async fn a_fund_ft_does_not_hold_is_asked_once_a_day() {
    let market = market().await;
    let unknown = held_kind(&market, InstrumentKind::Fund, "FI4000261128", "0P999998.F").await;
    enable_ft(&market).await;

    tick(&market).await;
    let attempt = breakdown::last_attempt(&market.app.state.pool, unknown)
        .await
        .expect("the attempt");
    assert!(attempt.is_some(), "the failed attempt was not recorded");

    // The next tick within the day does not ask again: a minute later the
    // attempt stands and FT is not called for it.
    market.app.advance(jiff::SignedDuration::from_secs(60));
    let asked = market.yahoo.holdings_requests();
    tick(&market).await;
    assert_eq!(
        market.yahoo.holdings_requests(),
        asked,
        "FT was asked again"
    );
    let again = breakdown::last_attempt(&market.app.state.pool, unknown)
        .await
        .expect("the attempt");
    assert_eq!(again, attempt);
    assert_eq!(breakdown(&market, unknown).await["not_broken_down"], true);
}

#[tokio::test]
async fn a_fetched_row_is_stored_with_its_day() {
    let market = market().await;
    let instrument = held_kind(
        &market,
        InstrumentKind::Fund,
        "FI4000315700",
        "0P0001DHRJ.F",
    )
    .await;
    let weights = [Weight {
        dimension: Dimension::Region,
        key: "europe".to_owned(),
        weight: "100".parse().expect("decimal"),
        source: Source::Ft,
        as_of: Some("2026-10-31".to_owned()),
    }];

    let stored = breakdown::store_fetched(&market.app.state.pool, instrument, &weights)
        .await
        .expect("stored");
    assert_eq!(stored, 1);

    let view = breakdown(&market, instrument).await;
    assert_eq!(view["regions"]["source"], "ft");
    assert_eq!(view["regions"]["as_of"], "2026-10-31");
    // A second fetch replaces its own rows rather than adding to them.
    breakdown::store_fetched(&market.app.state.pool, instrument, &weights)
        .await
        .expect("stored again");
    let view = breakdown(&market, instrument).await;
    assert_eq!(view["regions"]["weights"].as_array().map(Vec::len), Some(1));
}
