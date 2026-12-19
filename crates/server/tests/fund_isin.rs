//! Adding the ISIN of a fund that was stored without one, and the price sources
//! that ISIN opens.

mod common;

use axum::http::{Method, StatusCode};
use common::{
    Reply,
    instrument_steps::{Market, market},
    portfolio_steps::error,
};
use saffron_core::instrument::InstrumentKind;
use saffron_db::instruments::{self, NewInstrument, NewListing};
use serde_json::{Value, json};

/// On OP's recorded list, with a NAV for 2026-09-30.
const OP_ISIN: &str = "FI4000108436";
/// On FT's recorded answers, and not asked of OP once OP is off.
const FT_ISIN: &str = "FI4000315700";
/// A valid ISIN neither recorded source lists as a fund.
const UNLISTED_ISIN: &str = "US0378331005";

/// An instrument Yahoo lists under a symbol it has no price for.
async fn seed(
    market: &Market,
    name: &str,
    kind: InstrumentKind,
    isin: Option<&str>,
    currency: &str,
) -> i64 {
    let new = NewInstrument {
        kind,
        name,
        isin,
        currency,
    };
    let listing = NewListing {
        provider: "yahoo",
        symbol: name,
        exchange: None,
        currency,
        timezone: None,
    };
    let now = "2026-11-25T12:00:00Z".parse().expect("timestamp");
    instruments::create(&market.app.state.pool, new, listing, now)
        .await
        .expect("the seeded instrument")
}

async fn fund(market: &Market) -> i64 {
    seed(market, "LEGACY", InstrumentKind::Fund, None, "EUR").await
}

async fn check(market: &Market, id: i64, isin: &str) -> Reply {
    market
        .app
        .get(&format!("/api/instruments/{id}/isin?isin={isin}"))
        .cookie(&market.admin)
        .send()
        .await
}

async fn save(market: &Market, id: i64, isin: &str) -> Reply {
    market
        .app
        .call(Method::PUT, &format!("/api/instruments/{id}/isin"))
        .cookie(&market.admin)
        .json(json!({ "isin": isin }))
        .send()
        .await
}

async fn switches(market: &Market, op: bool, ft: bool) {
    let reply = market
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&market.admin)
        .json(json!({ "op_funds": op, "ft_fallback": ft }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK);
}

async fn refresh(market: &Market) -> Value {
    let reply = market
        .app
        .post("/api/prices/refresh")
        .cookie(&market.admin)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    reply.json()
}

async fn stored_isin(market: &Market, id: i64) -> Option<String> {
    instruments::get(&market.app.state.pool, id)
        .await
        .expect("read")
        .expect("instrument")
        .isin
}

#[tokio::test]
async fn a_saved_isin_lets_the_next_refresh_price_the_fund() {
    let market = market().await;
    let id = fund(&market).await;
    let before = refresh(&market).await;

    let saved = save(&market, id, OP_ISIN).await;
    let after = refresh(&market).await;

    let view = market
        .app
        .get(&format!("/api/instruments/{id}"))
        .cookie(&market.admin)
        .send()
        .await
        .json();
    assert_eq!(
        (
            before["failed_names"].clone(),
            saved.status,
            saved.json()["isin"].clone(),
            after["failed_names"].clone(),
            view["latest_price"]["close"].clone(),
            view["latest_price"]["source"].clone(),
        ),
        (
            json!(["LEGACY"]),
            StatusCode::OK,
            json!(OP_ISIN),
            json!([]),
            json!("213.79"),
            json!("op"),
        )
    );
}

#[tokio::test]
async fn a_fund_whose_price_op_confirms_is_not_a_failure() {
    let market = market().await;
    let id = fund(&market).await;
    save(&market, id, OP_ISIN).await;
    refresh(&market).await;

    let again = refresh(&market).await;

    assert_eq!(
        (again["quotes"].clone(), again["failed"].clone()),
        (json!(0), json!(0))
    );
}

#[tokio::test]
async fn a_check_names_the_fund_and_stores_nothing() {
    let market = market().await;
    let id = fund(&market).await;

    let reply = check(&market, id, "fi4000108436").await;

    assert_eq!(reply.status, StatusCode::OK);
    let body = reply.json();
    assert_eq!(
        (body["isin"].clone(), body["provider"].clone()),
        (json!(OP_ISIN), json!("op"))
    );
    assert!(
        body["name"].as_str().is_some_and(|name| !name.is_empty()),
        "{body}"
    );
    assert_eq!(stored_isin(&market, id).await, None);
}

#[tokio::test]
async fn ft_names_the_fund_when_op_is_off() {
    let market = market().await;
    let id = fund(&market).await;
    switches(&market, false, true).await;

    let body = check(&market, id, FT_ISIN).await.json();

    assert_eq!(
        body,
        json!({ "isin": FT_ISIN, "name": "OP-Suomi Indeksi B", "provider": "ft" })
    );
}

#[tokio::test]
async fn an_isin_no_source_lists_is_refused() {
    let market = market().await;
    let id = fund(&market).await;
    switches(&market, true, true).await;

    let reply = save(&market, id, UNLISTED_ISIN).await;

    assert_eq!(
        error(&reply),
        (StatusCode::BAD_REQUEST, json!("unknown_isin"))
    );
    assert_eq!(stored_isin(&market, id).await, None);
}

#[tokio::test]
async fn an_isin_cannot_be_checked_with_both_sources_off() {
    let market = market().await;
    let id = fund(&market).await;
    switches(&market, false, false).await;

    let reply = save(&market, id, OP_ISIN).await;

    assert_eq!(
        error(&reply),
        (StatusCode::CONFLICT, json!("fund_sources_off"))
    );
}

#[tokio::test]
async fn an_unreachable_source_is_not_an_unknown_isin() {
    let market = market().await;
    let id = fund(&market).await;
    market.yahoo.fail_with(StatusCode::INTERNAL_SERVER_ERROR);

    let reply = save(&market, id, OP_ISIN).await;

    assert_eq!(
        error(&reply),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            json!("provider_unavailable")
        )
    );
}

#[tokio::test]
async fn an_isin_priced_in_another_currency_is_refused() {
    let market = market().await;
    let id = seed(&market, "LEGACY", InstrumentKind::Fund, None, "USD").await;

    let reply = save(&market, id, OP_ISIN).await;

    assert_eq!(
        error(&reply),
        (StatusCode::BAD_REQUEST, json!("currency_mismatch"))
    );
}

#[tokio::test]
async fn an_isin_another_instrument_has_is_refused() {
    let market = market().await;
    seed(&market, "OTHER", InstrumentKind::Fund, Some(OP_ISIN), "EUR").await;
    let id = fund(&market).await;

    let reply = save(&market, id, OP_ISIN).await;

    assert_eq!(error(&reply), (StatusCode::CONFLICT, json!("isin_taken")));
}

#[tokio::test]
async fn a_known_isin_is_not_replaced() {
    let market = market().await;
    let id = seed(
        &market,
        "LEGACY",
        InstrumentKind::Fund,
        Some(FT_ISIN),
        "EUR",
    )
    .await;

    let reply = save(&market, id, OP_ISIN).await;

    assert_eq!(error(&reply), (StatusCode::CONFLICT, json!("isin_known")));
    assert_eq!(stored_isin(&market, id).await.as_deref(), Some(FT_ISIN));
}

#[tokio::test]
async fn a_stock_takes_no_isin_here() {
    let market = market().await;
    let id = seed(&market, "LEGACY", InstrumentKind::Stock, None, "EUR").await;

    let reply = save(&market, id, OP_ISIN).await;

    assert_eq!(
        error(&reply),
        (StatusCode::BAD_REQUEST, json!("not_a_fund"))
    );
}

#[tokio::test]
async fn a_malformed_isin_is_refused_without_asking_a_source() {
    let market = market().await;
    let id = fund(&market).await;

    let reply = save(&market, id, "FI4000108437").await;

    assert_eq!(
        (error(&reply), market.yahoo.requests()),
        ((StatusCode::BAD_REQUEST, json!("invalid_isin")), 0)
    );
}

#[tokio::test]
async fn a_saved_isin_is_audited() {
    let market = market().await;
    let id = fund(&market).await;

    save(&market, id, OP_ISIN).await;

    let row: (String, String) =
        sqlx::query_as("SELECT action, target FROM audit_log ORDER BY id DESC LIMIT 1")
            .fetch_one(&market.app.state.pool)
            .await
            .expect("audit");
    assert_eq!(row, ("instrument.isin".to_owned(), "LEGACY".to_owned()));
}
