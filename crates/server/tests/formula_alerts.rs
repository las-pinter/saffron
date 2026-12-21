//! Formula alerts in the daily pass: one fire per match, the cooldown, skipped
//! evaluations, and the notification text.

mod common;

use std::collections::BTreeSet;

use axum::http::StatusCode;
use common::{
    TestApp, book_steps,
    market_steps::add_prices,
    portfolio_steps::{household, portfolio},
};
use saffron_core::instrument::InstrumentKind;
use serde_json::{Value, json};

struct Fixture {
    app: TestApp,
    admin: String,
    portfolio: Value,
    ten: i64,
    one: i64,
    unpriced: i64,
}

/// A portfolio holding ten units of one stock and one of another.
async fn fixture() -> Fixture {
    let common::portfolio_steps::Household { app, admin, .. } = household().await;
    let portfolio = portfolio(&app, &admin, "Home").await;
    let account = book_steps::account(
        &app,
        &admin,
        &portfolio,
        json!({ "name": "Book", "kind": "book_entry", "tracks_cash": true }),
    )
    .await;
    let ten = book_steps::instrument(&app, "Nokia", InstrumentKind::Stock, "EUR").await;
    let one = book_steps::instrument(&app, "Kone", InstrumentKind::Stock, "EUR").await;
    let unpriced = book_steps::instrument(&app, "Unpriced", InstrumentKind::Stock, "EUR").await;
    book_steps::record(
        &app,
        &admin,
        &portfolio,
        book_steps::deposit(account, "2025-11-20", "1000"),
    )
    .await;
    for (instrument, quantity) in [(ten, "10"), (one, "1")] {
        book_steps::record(
            &app,
            &admin,
            &portfolio,
            json!({
                "account_id": account, "instrument_id": instrument, "kind": "buy",
                "date": "2025-12-01", "quantity": quantity, "price": "10",
            }),
        )
        .await;
        add_prices(
            &app,
            instrument,
            "EUR",
            &[("2025-12-01", "10"), ("2026-10-01", "20")],
        )
        .await;
    }
    // A held instrument no price values: its holding fields are unavailable.
    book_steps::record(
        &app,
        &admin,
        &portfolio,
        json!({
            "account_id": account, "instrument_id": unpriced, "kind": "buy",
            "date": "2025-12-01", "quantity": "1", "price": "10",
        }),
    )
    .await;
    Fixture {
        app,
        admin,
        portfolio,
        ten,
        one,
        unpriced,
    }
}

/// Stores a formula with its alert on; returns its view.
async fn formula(fixture: &Fixture, body: Value) -> Value {
    let reply = fixture
        .app
        .post(&format!("/api/portfolios/{}/formulas", fixture.portfolio))
        .cookie(&fixture.admin)
        .json(body)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()
}

/// Runs the alert pass now and returns the alerts it stored.
async fn run(fixture: &Fixture) -> Vec<Value> {
    let reply = fixture
        .app
        .post(&format!("/api/portfolios/{}/alerts/run", fixture.portfolio))
        .cookie(&fixture.admin)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply
        .json()
        .as_array()
        .expect("the fired alerts are a list")
        .clone()
}

#[tokio::test]
async fn a_portfolio_formula_fires_once_and_waits_out_the_cooldown() {
    let f = fixture().await;
    formula(
        &f,
        json!({
            "name": "Value",
            "scope": "portfolio",
            "expression": "portfolio.holdings_count > 0",
            "alert": { "enabled": true },
        }),
    )
    .await;

    let alerts = run(&f).await;
    assert_eq!(alerts.len(), 1, "{alerts:?}");
    assert_eq!(alerts[0]["kind"], json!("formula"));
    assert_eq!(alerts[0]["detail"], json!("Value"));
    assert_eq!(alerts[0]["instrument_id"], Value::Null);
    assert_eq!(alerts[0]["value"], json!("1"));
    assert_eq!(alerts[0]["threshold"], Value::Null);

    let again = run(&f).await;
    assert!(again.is_empty(), "the cooldown holds: {again:?}");
}

#[tokio::test]
async fn a_holding_formula_fires_for_each_matching_holding() {
    let f = fixture().await;
    formula(
        &f,
        json!({
            "name": "Lots",
            "scope": "holding",
            "expression": "holding.quantity > 5",
            "alert": { "enabled": true },
        }),
    )
    .await;

    let alerts = run(&f).await;
    assert_eq!(alerts.len(), 1, "{alerts:?}");
    assert_eq!(alerts[0]["kind"], json!("formula"));
    assert_eq!(alerts[0]["detail"], json!("Lots"));
    assert_eq!(alerts[0]["instrument_id"], json!(f.ten));
    assert_ne!(alerts[0]["instrument_id"], json!(f.one));
}

#[tokio::test]
async fn a_skipped_formula_raises_no_alert() {
    let f = fixture().await;
    for (name, expression) in [("Broken", "1 / 0 > 0"), ("Not boolean", "1 + 1")] {
        formula(
            &f,
            json!({
                "name": name,
                "scope": "portfolio",
                "expression": expression,
                "alert": { "enabled": true },
            }),
        )
        .await;
    }

    let alerts = run(&f).await;
    assert!(alerts.is_empty(), "an unusable formula skips: {alerts:?}");
}

#[tokio::test]
async fn an_unavailable_holding_skips_its_formula() {
    let f = fixture().await;
    // The unpriced holding's weight is unavailable, not zero, so the rule skips.
    let holding = formula(
        &f,
        json!({
            "name": "Weight",
            "scope": "holding",
            "expression": "holding.weight_percent > 100",
            "alert": { "enabled": true },
        }),
    )
    .await;
    assert_eq!(holding["alert"]["enabled"], json!(true));

    let alerts = run(&f).await;
    assert!(alerts.is_empty(), "{alerts:?}");
}

#[tokio::test]
async fn a_holding_formula_fires_for_every_matching_instrument() {
    let f = fixture().await;
    formula(
        &f,
        json!({
            "name": "Any",
            "scope": "holding",
            "expression": "holding.quantity > 0",
            "alert": { "enabled": true },
        }),
    )
    .await;

    let alerts = run(&f).await;
    let ids: BTreeSet<i64> = alerts
        .iter()
        .filter_map(|alert| alert["instrument_id"].as_i64())
        .collect();
    assert_eq!(
        ids,
        BTreeSet::from([f.ten, f.one, f.unpriced]),
        "{alerts:?}"
    );
}

#[tokio::test]
async fn a_second_accounts_match_is_not_lost() {
    let f = fixture().await;
    let second = book_steps::account(
        &f.app,
        &f.admin,
        &f.portfolio,
        json!({ "name": "Second", "kind": "book_entry", "tracks_cash": true }),
    )
    .await;
    book_steps::record(
        &f.app,
        &f.admin,
        &f.portfolio,
        json!({
            "account_id": second, "instrument_id": f.ten, "kind": "buy",
            "date": "2025-12-01", "quantity": "1", "price": "10",
        }),
    )
    .await;
    formula(
        &f,
        json!({
            "name": "Single",
            "scope": "holding",
            "expression": "holding.quantity == 1",
            "alert": { "enabled": true },
        }),
    )
    .await;

    let alerts = run(&f).await;
    let ids: BTreeSet<i64> = alerts
        .iter()
        .filter_map(|alert| alert["instrument_id"].as_i64())
        .collect();
    assert!(
        ids.contains(&f.ten),
        "the second account's match fires: {ids:?}"
    );
    assert_eq!(
        ids,
        BTreeSet::from([f.ten, f.one, f.unpriced]),
        "{alerts:?}"
    );
}

#[tokio::test]
async fn the_three_sell_rule_templates_fire_on_their_matches() {
    let f = fixture().await;
    // The shape each template needs: `one` is 40% below its peak, the larger
    // holding is most of the portfolio, and `one`'s reason is marked broken.
    add_prices(&f.app, f.one, "EUR", &[("2026-11-01", "12")]).await;
    // A weight reads only when every holding has a price; the third one is
    // priced here so the cap has a total to measure against.
    add_prices(&f.app, f.unpriced, "EUR", &[("2025-12-01", "10")]).await;
    let reply = f
        .app
        .call(
            axum::http::Method::PUT,
            &format!(
                "/api/portfolios/{}/instruments/{}/reason",
                f.portfolio, f.one
            ),
        )
        .cookie(&f.admin)
        .json(json!({ "reason": "A long-term core holding.", "broken": true }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());

    for (name, expression) in [
        ("Fall from peak", "holding.fall_from_peak_percent >= 20"),
        ("Weight cap", "holding.weight_percent > 10"),
        ("Broken reason", "holding.reason_broken"),
    ] {
        formula(
            &f,
            json!({
                "name": name,
                "scope": "holding",
                "expression": expression,
                "alert": { "enabled": true },
            }),
        )
        .await;
    }

    let alerts = run(&f).await;
    let fired: Vec<(String, i64)> = alerts
        .iter()
        .map(|alert| {
            (
                alert["detail"].as_str().expect("detail").to_owned(),
                alert["instrument_id"].as_i64().expect("instrument"),
            )
        })
        .collect();
    assert_eq!(
        fired.len(),
        3,
        "each template fires once and a holding with no fall does not: {alerts:?}"
    );
    assert!(
        fired.contains(&("Fall from peak".to_owned(), f.one)),
        "a 40% fall from the peak fires: {fired:?}"
    );
    assert!(
        fired.contains(&("Weight cap".to_owned(), f.ten)),
        "the 90% holding trips a 10% cap: {fired:?}"
    );
    assert!(
        fired.contains(&("Broken reason".to_owned(), f.one)),
        "a broken reason fires: {fired:?}"
    );
}

#[tokio::test]
async fn the_fall_reads_the_last_five_years_only() {
    let f = fixture().await;
    // A close before the five-year window must not lift the peak: the recent
    // closes decide the fall.
    add_prices(&f.app, f.one, "EUR", &[("2019-06-03", "100")]).await;

    for (expression, expected) in [
        ("holding.fall_from_peak_percent < 50", "true"),
        ("holding.fall_from_peak_percent > 50", "false"),
    ] {
        let reply = f
            .app
            .post(&format!("/api/portfolios/{}/formulas/preview", f.portfolio))
            .cookie(&f.admin)
            .json(json!({
                "scope": "holding",
                "expression": expression,
                "instrument_id": f.one,
            }))
            .send()
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        assert_eq!(
            reply.json()["values"][0]["text"],
            json!(expected),
            "{expression}"
        );
    }
}
