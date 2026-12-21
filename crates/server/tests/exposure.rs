//! The exposure map over HTTP: a stock and two funds, one of them with a
//! breakdown, give hand-computed weights; a fund with none is listed as not
//! broken down.

mod common;

use axum::http::StatusCode;
use common::{
    book_steps::{self, deposit},
    instrument_steps::{Market, market},
    market_steps::add_prices,
    portfolio_steps::portfolio,
};
use saffron_core::instrument::InstrumentKind;
use saffron_db::{
    breakdown::{self, Dimension, Source, Weight},
    instruments::{self, NewInstrument, NewListing},
};
use serde_json::{Value, json};

/// An instrument with one listing; its region derives from the listing.
async fn held(
    market: &Market,
    kind: InstrumentKind,
    name: &str,
    symbol: &str,
    isin: Option<&str>,
) -> i64 {
    let new = NewInstrument {
        kind,
        name,
        isin,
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

/// Buys `quantity` of `instrument` at `price` in `account`.
async fn buy(
    market: &Market,
    portfolio: &Value,
    account: i64,
    instrument: i64,
    quantity: &str,
    price: &str,
) {
    let reply = market
        .app
        .post(&format!(
            "/api/portfolios/{}/transactions",
            portfolio.as_i64().expect("portfolio id")
        ))
        .cookie(&market.admin)
        .json(json!({
            "account_id": account,
            "instrument_id": instrument,
            "kind": "buy",
            "date": "2026-11-20",
            "quantity": quantity,
            "price": price,
            "fee": "0",
        }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.json());
}

async fn exposure(market: &Market, portfolio: &Value) -> Value {
    let reply = market
        .app
        .get(&format!(
            "/api/portfolios/{}/exposure",
            portfolio.as_i64().expect("portfolio id")
        ))
        .cookie(&market.admin)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());
    reply.json()
}

/// Signs `name` in and returns their session cookie.
async fn member_cookie_as(market: &Market, name: &str) -> String {
    market
        .app
        .login(name, common::USER_PASSWORD)
        .await
        .session_cookie()
        .expect("a session cookie")
}

/// The fund's hand-entered breakdown: 60/40 regions, all technology, USD, and
/// a tenth of it in Apple.
async fn enter_fund_breakdown(market: &Market, fund: i64) {
    let weights = [
        Weight {
            dimension: Dimension::Region,
            key: "north_america".to_owned(),
            weight: "60".parse().expect("decimal"),
            source: Source::Hand,
            as_of: None,
        },
        Weight {
            dimension: Dimension::Region,
            key: "europe".to_owned(),
            weight: "40".parse().expect("decimal"),
            source: Source::Hand,
            as_of: None,
        },
        Weight {
            dimension: Dimension::Sector,
            key: "technology".to_owned(),
            weight: "100".parse().expect("decimal"),
            source: Source::Hand,
            as_of: None,
        },
        Weight {
            dimension: Dimension::Currency,
            key: "USD".to_owned(),
            weight: "100".parse().expect("decimal"),
            source: Source::Hand,
            as_of: None,
        },
        Weight {
            dimension: Dimension::Holding,
            key: "Apple Inc.".to_owned(),
            weight: "10".parse().expect("decimal"),
            source: Source::Hand,
            as_of: None,
        },
    ];
    breakdown::replace(
        &market.app.state.pool,
        fund,
        &[
            Dimension::Region,
            Dimension::Sector,
            Dimension::Currency,
            Dimension::Holding,
        ],
        &weights,
    )
    .await
    .expect("the fund's breakdown");
}

/// The percent of `key` in `buckets`, or zero.
fn percent(buckets: &Value, key: &str) -> String {
    buckets
        .as_array()
        .expect("the buckets")
        .iter()
        .find(|bucket| bucket["key"] == key)
        .map_or_else(
            || "0".to_owned(),
            |bucket| bucket["percent"].as_str().unwrap_or("0").to_owned(),
        )
}

#[tokio::test]
async fn a_stock_and_two_funds_give_hand_computed_weights() {
    let market = market().await;
    let portfolio = portfolio(&market.app, &market.admin, "Main").await;
    let account = book_steps::account(
        &market.app,
        &market.admin,
        &portfolio,
        json!({ "name": "Book", "kind": "book_entry", "tracks_cash": true }),
    )
    .await;
    book_steps::record(
        &market.app,
        &market.admin,
        &portfolio,
        deposit(account, "2026-11-19", "2000"),
    )
    .await;

    // A European stock: 100 units at 10 is 1000.
    let stock = held(&market, InstrumentKind::Stock, "Nokia", "NOKIA.HE", None).await;
    // A fund with a breakdown: 10 units at 50 is 500.
    let fund = held(
        &market,
        InstrumentKind::Fund,
        "OP-World",
        "0P0000ABC.F",
        Some("FI4000261128"),
    )
    .await;
    // A fund with none: 5 units at 100 is 500, and a small one beside it so the
    // not-broken-down list has an order to prove.
    let bare = held(
        &market,
        InstrumentKind::Fund,
        "Bare Fund",
        "0P0000ABD.F",
        Some("FI4000439971"),
    )
    .await;
    let small = held(
        &market,
        InstrumentKind::Fund,
        "Small Fund",
        "0P0000ABE.F",
        Some("FI4000439972"),
    )
    .await;
    for instrument in [stock, fund, bare, small] {
        add_prices(&market.app, instrument, "EUR", &[("2026-11-24", "0")]).await;
    }
    // Prices are stored by the book close; set each instrument's close directly.
    for (instrument, close) in [(stock, "10"), (fund, "50"), (bare, "100"), (small, "1")] {
        sqlx::query("UPDATE prices SET close = ? WHERE instrument_id = ?")
            .bind(close)
            .bind(instrument)
            .execute(&market.app.state.pool)
            .await
            .expect("the price");
    }
    buy(&market, &portfolio, account, stock, "100", "10").await;
    buy(&market, &portfolio, account, fund, "10", "50").await;
    buy(&market, &portfolio, account, bare, "4.9", "100").await;
    buy(&market, &portfolio, account, small, "10", "1").await;

    enter_fund_breakdown(&market, fund).await;

    let view = exposure(&market, &portfolio).await;

    assert_eq!(view["total"], "2000", "{view}");
    // Every holding is equity.
    assert_eq!(percent(&view["asset_classes"], "equity"), "100");
    // The stock is 50% in Europe; the fund spreads its 25% 60/40; the bare fund
    // counts whole in its derived region, Europe.
    assert_eq!(percent(&view["regions"], "europe"), "85");
    assert_eq!(percent(&view["regions"], "north_america"), "15");
    // Sectors: the stock and the bare fund have none, the fund is all technology.
    assert_eq!(percent(&view["sectors"], "technology"), "25");
    assert_eq!(percent(&view["sectors"], "unknown"), "75");
    // Currencies: the stock counts in EUR, the fund in USD, and the bare fund is
    // unknown, since it is a fund with no breakdown.
    assert_eq!(percent(&view["currencies"], "EUR"), "50");
    assert_eq!(percent(&view["currencies"], "USD"), "25");
    assert_eq!(percent(&view["currencies"], "unknown"), "25");
    // The company held through the fund: 10% of its 25%.
    assert_eq!(view["companies"][0]["name"], "Apple Inc.", "{view}");
    assert_eq!(view["companies"][0]["percent"], "2.5");
    assert_eq!(view["not_broken_down"][0]["name"], "Bare Fund");
    assert_eq!(view["not_broken_down"][0]["percent"], "24.5");
    // The list is largest first, by value and not by text length.
    assert_eq!(view["not_broken_down"][1]["name"], "Small Fund");
    assert_eq!(view["not_broken_down"][1]["percent"], "0.5");
}

#[tokio::test]
async fn cash_counts_as_its_own_asset_class_in_the_base_currency() {
    let market = market().await;
    let portfolio = portfolio(&market.app, &market.admin, "Main").await;
    let account = book_steps::account(
        &market.app,
        &market.admin,
        &portfolio,
        json!({ "name": "Book", "kind": "book_entry", "tracks_cash": true }),
    )
    .await;
    book_steps::record(
        &market.app,
        &market.admin,
        &portfolio,
        deposit(account, "2026-11-19", "500"),
    )
    .await;

    let view = exposure(&market, &portfolio).await;

    assert_eq!(view["total"], "500", "{view}");
    assert_eq!(percent(&view["asset_classes"], "cash"), "100");
    assert_eq!(percent(&view["regions"], "global"), "100");
    assert_eq!(percent(&view["currencies"], "EUR"), "100");
    assert_eq!(percent(&view["sectors"], "unknown"), "100");
    assert_eq!(view["companies"], json!([]));
    assert_eq!(view["not_broken_down"], json!([]));
}

#[tokio::test]
async fn cash_without_a_rate_is_named_and_left_out() {
    let market = market().await;
    let portfolio = portfolio(&market.app, &market.admin, "Main").await;
    let account = book_steps::account(
        &market.app,
        &market.admin,
        &portfolio,
        json!({ "name": "Dollar book", "kind": "book_entry", "currency": "USD", "tracks_cash": true }),
    )
    .await;
    book_steps::record(
        &market.app,
        &market.admin,
        &portfolio,
        deposit(account, "2026-11-19", "100"),
    )
    .await;

    let view = exposure(&market, &portfolio).await;

    // No USD rate is stored, so the cash counts nowhere and the answer says why.
    assert_eq!(view["total"], "0", "{view}");
    assert_eq!(view["asset_classes"], json!([]), "{view}");
    assert_eq!(view["unpriced_currencies"], json!(["USD"]), "{view}");
}

#[tokio::test]
async fn a_member_without_access_does_not_read_the_map() {
    let market = market().await;
    let portfolio = portfolio(&market.app, &market.admin, "Main").await;
    let reply = exposure(&market, &portfolio).await;
    assert!(reply["asset_classes"].is_array(), "{reply}");

    market.app.create_user(&market.admin, "outsider").await;
    let cookie = member_cookie_as(&market, "outsider").await;
    let reply = market
        .app
        .get(&format!(
            "/api/portfolios/{}/exposure",
            portfolio.as_i64().expect("portfolio id")
        ))
        .cookie(&cookie)
        .send()
        .await;
    // The guard hides a portfolio the caller cannot see.
    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.json());
}
