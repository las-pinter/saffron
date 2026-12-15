//! Data odds over HTTP: the three horizons, the stand-in filling a horizon the
//! instrument cannot reach, and the benchmark share.

mod common;

use axum::http::{Method, StatusCode};
use common::{
    instrument_steps::{Market, market},
    market_steps::{add_fx, add_prices},
    portfolio_steps::portfolio,
};
use saffron_core::instrument::InstrumentKind;
use saffron_db::instruments::{self, NewInstrument, NewListing};
use serde_json::{Value, json};

/// An instrument in `currency` stored with one Yahoo listing and no region, so
/// its region derives from the symbol suffix.
async fn instrument_in(
    market: &Market,
    name: &str,
    isin: Option<&str>,
    symbol: &str,
    currency: &str,
) -> i64 {
    let new = NewInstrument {
        kind: InstrumentKind::Stock,
        name,
        isin,
        currency,
    };
    let listing = NewListing {
        provider: "yahoo",
        symbol,
        exchange: None,
        currency,
        timezone: None,
    };
    let now = "2026-11-25T12:00:00Z".parse().expect("timestamp");
    instruments::create(&market.app.state.pool, new, listing, now)
        .await
        .expect("the seeded instrument")
}

async fn instrument(market: &Market, name: &str, isin: Option<&str>, symbol: &str) -> i64 {
    instrument_in(market, name, isin, symbol, "EUR").await
}

async fn odds(market: &Market, portfolio: i64, instrument: i64) -> Value {
    market
        .app
        .get(&format!(
            "/api/portfolios/{portfolio}/instruments/{instrument}/odds"
        ))
        .cookie(&market.admin)
        .send()
        .await
        .json()
}

async fn choose(market: &Market, instrument: i64, symbol: impl Into<Value>) -> StatusCode {
    market
        .app
        .call(
            Method::PUT,
            &format!("/api/instruments/{instrument}/stand-in"),
        )
        .cookie(&market.admin)
        .json(json!({ "symbol": symbol.into() }))
        .send()
        .await
        .status
}

#[tokio::test]
async fn the_odds_use_the_instrument_and_the_stand_in_for_a_short_horizon() {
    let market = market().await;
    let portfolio = portfolio(&market.app, &market.admin, "Home")
        .await
        .as_i64()
        .expect("id");
    let id = instrument(&market, "Deep", None, "DEEP.HE").await;
    add_prices(
        &market.app,
        id,
        "EUR",
        &[
            ("2024-01-02", "100"),
            ("2025-01-02", "110"),
            ("2026-01-02", "121"),
        ],
    )
    .await;

    let before = odds(&market, portfolio, id).await;
    let one = &before["horizons"][0];
    assert_eq!(one["years"], json!(1));
    assert_eq!(one["source"], json!("instrument"));
    assert_eq!(one["periods"], json!(2));
    assert_eq!(one["positive_percent"], json!("100"));
    assert_eq!(one["best_percent"], json!("10"));
    assert_eq!(one["stand_in"], json!(null));
    assert_eq!(before["horizons"][2]["source"], json!("none"));
    assert_eq!(before["horizons"][2]["periods"], json!(0));

    assert_eq!(choose(&market, id, "DEEP.HE").await, StatusCode::OK);

    let after = odds(&market, portfolio, id).await;
    let five = &after["horizons"][2];
    assert_eq!(five["source"], json!("stand_in"));
    assert_eq!(
        five["stand_in"],
        json!({ "symbol": "DEEP.HE", "chosen": true })
    );
    assert!(five["periods"].as_u64().expect("periods") > 0);
    assert_eq!(after["horizons"][0]["source"], json!("instrument"));

    // A stand-in with no history in the window changes the figures back.
    assert_eq!(choose(&market, id, "NOKIA.HE").await, StatusCode::OK);
    let none = odds(&market, portfolio, id).await;
    assert_eq!(none["horizons"][2]["source"], json!("none"));
}

#[tokio::test]
async fn the_odds_convert_foreign_prices_to_the_base_currency() {
    let market = market().await;
    let portfolio = portfolio(&market.app, &market.admin, "Home")
        .await
        .as_i64()
        .expect("id");
    let id = instrument_in(&market, "Deep", None, "DEEP.HE", "USD").await;
    add_prices(
        &market.app,
        id,
        "USD",
        &[
            ("2024-01-02", "100"),
            ("2025-01-02", "110"),
            ("2026-01-02", "121"),
        ],
    )
    .await;
    // USD per euro: 100 USD is 90.91 EUR, 110 is 91.67, and 121 is 96.80, so the
    // two one-year periods return 0.8333% and 5.6% in the base currency.
    add_fx(
        &market.app,
        "USD",
        &[
            ("2024-01-02", "1.10"),
            ("2025-01-02", "1.20"),
            ("2026-01-02", "1.25"),
        ],
    )
    .await;

    let view = odds(&market, portfolio, id).await;

    let one = &view["horizons"][0];
    assert_eq!(one["positive_percent"], json!("100"));
    assert_eq!(one["best_percent"], json!("5.6"));
    assert_eq!(one["worst_percent"], json!("0.8333"));
}

#[tokio::test]
async fn the_odds_measure_the_whole_stored_history() {
    let market = market().await;
    let portfolio = portfolio(&market.app, &market.admin, "Home")
        .await
        .as_i64()
        .expect("id");
    let id = instrument(&market, "Long", None, "LONG.HE").await;
    // Twenty yearly closes in March, so the window's first close is not on the
    // anniversary of the test's 25 November clock.
    let closes: Vec<(String, String)> = (2007..=2026)
        .map(|year| (format!("{year}-03-15"), "100".to_owned()))
        .collect();
    let borrowed: Vec<(&str, &str)> = closes
        .iter()
        .map(|(date, close)| (date.as_str(), close.as_str()))
        .collect();
    add_prices(&market.app, id, "EUR", &borrowed).await;

    let view = odds(&market, portfolio, id).await;

    assert_eq!(view["horizons"][0]["source"], json!("instrument"));
    assert_eq!(view["horizons"][0]["periods"], json!(19));
    assert_eq!(view["horizons"][1]["periods"], json!(17));
    assert_eq!(view["horizons"][2]["source"], json!("instrument"));
    assert_eq!(view["horizons"][2]["periods"], json!(15));
}

#[tokio::test]
async fn the_odds_measure_against_the_default_benchmark() {
    let market = market().await;
    let portfolio = portfolio(&market.app, &market.admin, "Home")
        .await
        .as_i64()
        .expect("id");
    let id = instrument(&market, "Deep", None, "DEEP.HE").await;
    add_prices(
        &market.app,
        id,
        "EUR",
        &[
            ("2024-01-02", "100"),
            ("2025-01-02", "110"),
            ("2026-01-02", "121"),
        ],
    )
    .await;
    let benchmark = instrument(&market, "World", Some("IE00B4L5Y983"), "IWDA.AS").await;
    add_prices(
        &market.app,
        benchmark,
        "EUR",
        &[
            ("2024-01-02", "100"),
            ("2025-01-02", "105"),
            ("2026-01-02", "110"),
        ],
    )
    .await;

    let view = odds(&market, portfolio, id).await;

    assert_eq!(view["benchmark"], json!("World"));
    assert_eq!(
        view["horizons"][0]["beat"],
        json!({ "percent": "100", "periods": 2 })
    );
}
