//! A fund's breakdown over HTTP: the not-broken-down read, a hand entry that
//! must sum to 100, replacement and clearing, and the audit row.

mod common;

use axum::http::{Method, StatusCode};
use common::{
    instrument_steps::{Market, market, member_cookie},
    market_steps::add_fx,
    portfolio_steps::portfolio,
};
use saffron_core::instrument::InstrumentKind;
use saffron_db::instruments::{self, NewInstrument, NewListing};
use serde_json::{Value, json};

/// A fund stored with one Yahoo listing, so its classification derives.
async fn fund(market: &Market) -> i64 {
    let new = NewInstrument {
        kind: InstrumentKind::Fund,
        name: "OP-World Index",
        isin: Some("FI4000261128"),
        currency: "EUR",
    };
    let listing = NewListing {
        provider: "yahoo",
        symbol: "0P0000ABC.F",
        exchange: None,
        currency: "EUR",
        timezone: None,
    };
    let now = "2026-11-25T12:00:00Z".parse().expect("timestamp");
    instruments::create(&market.app.state.pool, new, listing, now)
        .await
        .expect("the seeded fund")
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

async fn enter(market: &Market, instrument: i64, body: Value) -> common::Reply {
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
}

/// A whole breakdown, every dimension summing to 100.
fn whole() -> Value {
    json!({
        "regions": [
            {"key": "north_america", "weight": "70"},
            {"key": "europe", "weight": "20"},
            {"key": "asia", "weight": "10"},
        ],
        "sectors": [
            {"key": "technology", "weight": "60"},
            {"key": "healthcare", "weight": "40"},
        ],
        "currencies": [
            {"key": "USD", "weight": "71"},
            {"key": "EUR", "weight": "18"},
            {"key": "JPY", "weight": "11"},
        ],
        "holdings": [
            {"key": "Apple Inc.", "weight": "6.35"},
            {"key": "NVIDIA Corporation", "weight": "4.27"},
        ],
    })
}

#[tokio::test]
async fn a_fund_with_no_breakdown_reads_as_not_broken_down() {
    let market = market().await;
    let instrument = fund(&market).await;

    let view = breakdown(&market, instrument).await;

    assert_eq!(view["instrument_id"], instrument);
    assert_eq!(view["name"], "OP-World Index");
    assert_eq!(view["not_broken_down"], true);
    assert_eq!(view["regions"]["weights"], json!([]));
    assert_eq!(view["holdings"]["weights"], json!([]));
    assert!(view["regions"]["source"].is_null());
    // The fallback the exposure map uses: the fund's own class and region.
    assert_eq!(view["asset_class"], "equity");
    let region = view["region"].as_str().expect("a derived region");
    assert!(saffron_core::performance::REGIONS.contains(&region));
}

#[tokio::test]
async fn a_hand_entry_is_stored_and_read_back_largest_first() {
    let market = market().await;
    let instrument = fund(&market).await;

    let reply = enter(&market, instrument, whole()).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());

    let view = breakdown(&market, instrument).await;
    assert_eq!(view["not_broken_down"], false);
    assert_eq!(view["sectors"]["source"], "hand");
    assert_eq!(view["regions"]["weights"][0]["key"], "north_america");
    assert_eq!(view["regions"]["weights"][0]["weight"], "70");
    assert_eq!(view["regions"]["weights"][2]["key"], "asia");
    assert_eq!(view["sectors"]["weights"][0]["key"], "technology");
    assert_eq!(view["currencies"]["weights"][1]["key"], "EUR");
    assert_eq!(view["holdings"]["weights"][0]["key"], "Apple Inc.");
    assert_eq!(view["holdings"]["weights"][0]["weight"], "6.35");
}

#[tokio::test]
async fn weights_that_do_not_sum_to_a_hundred_are_refused_whole() {
    let market = market().await;
    let instrument = fund(&market).await;

    let reply = enter(
        &market,
        instrument,
        json!({
            "regions": [
                {"key": "north_america", "weight": "70"},
                {"key": "europe", "weight": "20"},
                {"key": "asia", "weight": "9.4"},
            ],
            "sectors": [{"key": "technology", "weight": "100"}],
        }),
    )
    .await;

    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.json());
    assert_eq!(reply.json()["error"], "weights_do_not_sum");
    // Nothing was stored, so the valid sector list did not land either.
    let view = breakdown(&market, instrument).await;
    assert_eq!(view["not_broken_down"], true);
    assert_eq!(view["sectors"]["weights"], json!([]));
}

#[tokio::test]
async fn half_a_point_off_is_accepted() {
    let market = market().await;
    let instrument = fund(&market).await;

    let reply = enter(
        &market,
        instrument,
        json!({ "regions": [
            {"key": "north_america", "weight": "70"},
            {"key": "europe", "weight": "30.5"},
        ] }),
    )
    .await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());
}

#[tokio::test]
async fn an_entry_replaces_the_hand_weights_and_an_empty_list_clears_one() {
    let market = market().await;
    let instrument = fund(&market).await;
    enter(&market, instrument, whole()).await;

    let reply = enter(
        &market,
        instrument,
        json!({ "holdings": [], "sectors": [{"key": "financials", "weight": "100"}] }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());

    let view = breakdown(&market, instrument).await;
    assert_eq!(view["holdings"]["weights"], json!([]));
    assert_eq!(view["sectors"]["weights"][0]["key"], "financials");
    // A dimension the body leaves out keeps its weights.
    assert_eq!(view["regions"]["weights"][0]["key"], "north_america");
    assert_eq!(view["not_broken_down"], false);
}

#[tokio::test]
async fn a_bad_key_or_weight_is_refused() {
    let market = market().await;
    let instrument = fund(&market).await;

    for (body, code) in [
        (
            json!({ "regions": [{"key": "atlantis", "weight": "100"}] }),
            "unknown_region",
        ),
        (
            json!({ "currencies": [{"key": "usd", "weight": "100"}] }),
            "invalid_currency",
        ),
        (
            json!({ "sectors": [{"key": "tech", "weight": "0"}] }),
            "invalid_weight",
        ),
        (
            json!({ "sectors": [{"key": "tech", "weight": "101"}] }),
            "invalid_weight",
        ),
        (
            json!({ "sectors": [
                {"key": "tech", "weight": "50"},
                {"key": "tech", "weight": "50"},
            ] }),
            "duplicate_key",
        ),
        (
            json!({ "sectors": [{"key": "   ", "weight": "100"}] }),
            "invalid_key",
        ),
    ] {
        let reply = enter(&market, instrument, body).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.json());
        assert_eq!(reply.json()["error"], code, "{}", reply.json());
    }

    assert_eq!(
        breakdown(&market, instrument).await["not_broken_down"],
        true
    );
}

#[tokio::test]
async fn more_than_twenty_holdings_are_refused() {
    let market = market().await;
    let instrument = fund(&market).await;
    let holdings: Vec<Value> = (0..21)
        .map(|index| json!({ "key": format!("Company {index}"), "weight": "1" }))
        .collect();

    let reply = enter(&market, instrument, json!({ "holdings": holdings })).await;

    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.json());
    assert_eq!(reply.json()["error"], "too_many_weights");
}

#[tokio::test]
async fn a_misspelled_dimension_is_refused_rather_than_ignored() {
    let market = market().await;
    let instrument = fund(&market).await;

    let reply = enter(
        &market,
        instrument,
        json!({ "regionss": [{"key": "europe", "weight": "100"}] }),
    )
    .await;

    assert_eq!(
        reply.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        reply.json()
    );
    assert_eq!(reply.json()["error"], "invalid_body");
}

#[tokio::test]
async fn a_hand_entry_replaces_rows_the_fetch_stored() {
    let market = market().await;
    let instrument = fund(&market).await;
    sqlx::query(
        "INSERT INTO instrument_breakdown (instrument_id, dimension, key, weight, source, as_of) \
         VALUES (?, 'sector', 'technology', ?, 'ft', '2026-10-31')",
    )
    .bind(instrument)
    .bind("100")
    .execute(&market.app.state.pool)
    .await
    .expect("the fetched row");

    let reply = enter(
        &market,
        instrument,
        json!({ "sectors": [{"key": "financials", "weight": "100"}] }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());

    let view = breakdown(&market, instrument).await;
    assert_eq!(view["sectors"]["weights"].as_array().map(Vec::len), Some(1));
    assert_eq!(view["sectors"]["weights"][0]["key"], "financials");
    assert_eq!(view["sectors"]["source"], "hand");
}

#[tokio::test]
async fn clearing_every_dimension_marks_the_fund_not_broken_down() {
    let market = market().await;
    let instrument = fund(&market).await;
    enter(&market, instrument, whole()).await;

    let reply = enter(
        &market,
        instrument,
        json!({ "regions": [], "sectors": [], "currencies": [], "holdings": [] }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());

    let view = breakdown(&market, instrument).await;
    assert_eq!(view["not_broken_down"], true);
    assert!(view["regions"]["source"].is_null());
}

#[tokio::test]
async fn a_key_of_sixty_four_characters_is_accepted_and_sixty_five_is_refused() {
    let market = market().await;
    let instrument = fund(&market).await;
    // A multi-byte character counts once, so 64 of them are accepted.
    let longest = "ä".repeat(64);
    let reply = enter(
        &market,
        instrument,
        json!({ "sectors": [{"key": longest, "weight": "100"}] }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());

    let too_long = "ä".repeat(65);
    let reply = enter(
        &market,
        instrument,
        json!({ "sectors": [{"key": too_long, "weight": "100"}] }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.json());
    assert_eq!(reply.json()["error"], "invalid_key");
}

#[tokio::test]
async fn a_currency_must_be_three_uppercase_letters() {
    let market = market().await;
    let instrument = fund(&market).await;

    for key in ["US", "USDX", "Usd"] {
        let reply = enter(
            &market,
            instrument,
            json!({ "currencies": [{"key": key, "weight": "100"}] }),
        )
        .await;
        assert_eq!(
            reply.status,
            StatusCode::BAD_REQUEST,
            "{key}: {}",
            reply.json()
        );
        assert_eq!(reply.json()["error"], "invalid_currency", "{key}");
    }
}

#[tokio::test]
async fn every_summed_dimension_checks_its_own_sum() {
    let market = market().await;
    let instrument = fund(&market).await;

    for body in [
        json!({ "sectors": [{"key": "technology", "weight": "90"}] }),
        json!({ "currencies": [
            {"key": "USD", "weight": "60"},
            {"key": "EUR", "weight": "39"},
        ] }),
    ] {
        let reply = enter(&market, instrument, body).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.json());
        assert_eq!(reply.json()["error"], "weights_do_not_sum");
    }
}

#[tokio::test]
async fn each_dimension_reports_its_own_source() {
    let market = market().await;
    let instrument = fund(&market).await;
    sqlx::query(
        "INSERT INTO instrument_breakdown (instrument_id, dimension, key, weight, source, as_of) \
         VALUES (?, 'region', 'north_america', '100', 'ft', '2026-10-31')",
    )
    .bind(instrument)
    .execute(&market.app.state.pool)
    .await
    .expect("the fetched row");
    enter(
        &market,
        instrument,
        json!({ "sectors": [{"key": "technology", "weight": "100"}] }),
    )
    .await;

    let view = breakdown(&market, instrument).await;
    assert_eq!(view["regions"]["source"], "ft");
    assert_eq!(view["regions"]["as_of"], "2026-10-31");
    assert_eq!(view["sectors"]["source"], "hand");
    assert!(view["sectors"]["as_of"].is_null());
}

#[tokio::test]
async fn a_weight_is_stored_in_canonical_text() {
    let market = market().await;
    let instrument = fund(&market).await;
    enter(
        &market,
        instrument,
        json!({ "sectors": [{"key": "technology", "weight": "100.000"}] }),
    )
    .await;

    let stored: String = sqlx::query_scalar(
        "SELECT weight FROM instrument_breakdown WHERE instrument_id = ? AND key = 'technology'",
    )
    .bind(instrument)
    .fetch_one(&market.app.state.pool)
    .await
    .expect("the stored weight");
    assert_eq!(stored, "100");
}

#[tokio::test]
async fn a_fund_broken_down_in_one_dimension_keeps_the_empty_ones_visible() {
    let market = market().await;
    let instrument = fund(&market).await;

    enter(
        &market,
        instrument,
        json!({ "holdings": [{"key": "Apple Inc.", "weight": "6.35"}] }),
    )
    .await;

    let view = breakdown(&market, instrument).await;
    // The mark speaks for the fund as a whole; the empty dimensions stay empty,
    // so a consumer applies the class and region fallback per dimension.
    assert_eq!(view["not_broken_down"], false);
    assert_eq!(view["regions"]["weights"], json!([]));
    assert!(view["regions"]["source"].is_null());
    assert_eq!(view["holdings"]["weights"][0]["key"], "Apple Inc.");
}

#[tokio::test]
async fn an_unknown_instrument_is_not_found() {
    let market = market().await;

    let reply = market
        .app
        .get("/api/instruments/999/breakdown")
        .cookie(&market.admin)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);

    let reply = enter(&market, 999, whole()).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_member_enters_a_breakdown_and_the_write_is_audited() {
    let market = market().await;
    let instrument = fund(&market).await;
    market.app.create_user(&market.admin, "member").await;
    let cookie = member_cookie(&market).await;

    let reply = market
        .app
        .call(
            Method::PUT,
            &format!("/api/instruments/{instrument}/breakdown"),
        )
        .cookie(&cookie)
        .json(json!({ "sectors": [{"key": "technology", "weight": "100"}] }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());

    let audited: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'instrument.breakdown'")
            .fetch_one(&market.app.state.pool)
            .await
            .expect("count the audit rows");
    assert_eq!(audited, 1);
}

#[tokio::test]
async fn the_breakdown_survives_a_portfolio_that_holds_the_fund() {
    let market = market().await;
    let instrument = fund(&market).await;
    add_fx(&market.app, "EUR", &[("2026-11-01", "1")]).await;
    let portfolio = portfolio(&market.app, &market.admin, "Main").await;
    let account = market
        .app
        .post(&format!(
            "/api/portfolios/{}/accounts",
            portfolio.as_i64().expect("the portfolio id")
        ))
        .cookie(&market.admin)
        .json(json!({ "name": "Book", "kind": "book_entry" }))
        .send()
        .await;
    assert_eq!(account.status, StatusCode::CREATED, "{}", account.json());
    enter(&market, instrument, whole()).await;

    let bought = market
        .app
        .post(&format!(
            "/api/portfolios/{}/transactions",
            portfolio.as_i64().expect("the portfolio id")
        ))
        .cookie(&market.admin)
        .json(json!({
            "account_id": account.json()["id"],
            "instrument_id": instrument,
            "kind": "buy",
            "date": "2026-11-20",
            "quantity": "10",
            "price": "10",
            "fee": "0",
        }))
        .send()
        .await;
    assert_eq!(bought.status, StatusCode::CREATED, "{}", bought.json());

    let view = breakdown(&market, instrument).await;
    assert_eq!(view["not_broken_down"], false);
    assert_eq!(view["regions"]["weights"][0]["key"], "north_america");
}
