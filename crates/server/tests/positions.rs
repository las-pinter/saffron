//! Positions over HTTP: every holding valued in the portfolio's currency, with
//! its weight, day change, and account-currency basis.

mod common;

use std::str::FromStr;

use axum::http::StatusCode;
use common::{
    TestApp, book_steps,
    market_steps::{add_fx, add_prices},
    portfolio_steps::{household, portfolio, share},
};
use rust_decimal::Decimal;
use saffron_core::instrument::InstrumentKind;
use serde_json::{Value, json};

struct Fixture {
    app: TestApp,
    cookie: String,
    portfolio: Value,
    account: i64,
    stock: i64,
}

/// A portfolio with a deposit and ten shares, priced at 55 yesterday and 60 today.
async fn fixture() -> Fixture {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let portfolio = portfolio(&app, &cookie, "Home").await;
    let account = account(&app, &cookie, &portfolio, "EUR").await;
    let stock = book_steps::instrument(&app, "Nokia", InstrumentKind::Stock, "EUR").await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        book_steps::deposit(account, "2026-11-24", "1000"),
    )
    .await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        json!({
            "account_id": account, "instrument_id": stock, "kind": "buy",
            "date": "2026-11-24", "quantity": "10", "price": "50",
        }),
    )
    .await;
    add_prices(
        &app,
        stock,
        "EUR",
        &[("2026-11-24", "55"), ("2026-11-25", "60")],
    )
    .await;
    Fixture {
        app,
        cookie,
        portfolio,
        account,
        stock,
    }
}

/// A book-entry account in `currency`.
async fn account(app: &TestApp, cookie: &str, portfolio: &Value, currency: &str) -> i64 {
    book_steps::account(
        app,
        cookie,
        portfolio,
        json!({ "name": "Book", "kind": "book_entry", "currency": currency, "tracks_cash": true }),
    )
    .await
}

async fn positions(app: &TestApp, cookie: &str, portfolio: &Value) -> Value {
    let reply = app
        .get(&format!("/api/portfolios/{portfolio}/positions"))
        .cookie(cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()
}

fn dec(value: &Value) -> Decimal {
    Decimal::from_str(value.as_str().expect("decimal text")).expect("a decimal")
}

/// The value is within `within` of `expected`.
fn near(actual: &Value, expected: &str, within: &str) {
    let expected = Decimal::from_str(expected).expect("decimal");
    let within = Decimal::from_str(within).expect("decimal");
    let difference = (dec(actual) - expected).abs();
    assert!(
        difference <= within,
        "{actual} is not within {within} of {expected}"
    );
}

#[tokio::test]
async fn a_holding_is_valued_with_its_weight_and_day_change() {
    let f = fixture().await;
    let body = positions(&f.app, &f.cookie, &f.portfolio).await;

    assert_eq!(body["base_currency"], json!("EUR"));
    assert_eq!(body["as_of"], json!("2026-11-25"));
    assert_eq!(body["total"], json!("1100"));
    let rows = body["positions"].as_array().expect("positions");
    assert_eq!(rows.len(), 1, "one account and one instrument");
    let row = &rows[0];
    assert_eq!(row["account_id"], json!(f.account));
    assert_eq!(row["instrument_id"], json!(f.stock));
    assert_eq!(row["instrument_name"], json!("Nokia"));
    assert_eq!(row["instrument_currency"], json!("EUR"));
    assert_eq!(row["quantity"], json!("10"));
    assert_eq!(row["value"], json!("600"));
    near(&row["weight_percent"], "54.5454", "0.0001");
    // Ten units rose from 55 to 60.
    assert_eq!(row["day_change_value"], json!("50"));
    near(&row["day_change_percent"], "9.0909", "0.0001");
    assert_eq!(row["cost_basis"], json!("500"));
    assert_eq!(row["average_cost"], json!("50"));
    assert_eq!(row["account_currency"], json!("EUR"));
    assert_eq!(row["average_cost_instrument"], json!("50"));
    assert_eq!(row["unrealised"], json!("100"));
    assert_eq!(row["latest_price"]["close"], json!("60"));
    assert_eq!(row["latest_price"]["date"], json!("2026-11-25"));
    assert_eq!(body["unpriced_instruments"], json!([]));
}

#[tokio::test]
async fn a_foreign_holding_is_valued_through_its_currency() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let portfolio = portfolio(&app, &cookie, "Home").await;
    let account = account(&app, &cookie, &portfolio, "USD").await;
    let stock = book_steps::instrument(&app, "Acme", InstrumentKind::Stock, "USD").await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        book_steps::deposit(account, "2026-11-24", "1000"),
    )
    .await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        json!({
            "account_id": account, "instrument_id": stock, "kind": "buy",
            "date": "2026-11-24", "quantity": "10", "price": "100",
        }),
    )
    .await;
    add_prices(
        &app,
        stock,
        "USD",
        &[("2026-11-24", "100"), ("2026-11-25", "110")],
    )
    .await;
    add_fx(
        &app,
        "USD",
        &[("2026-11-24", "1.10"), ("2026-11-25", "1.10")],
    )
    .await;

    let body = positions(&app, &cookie, &portfolio).await;

    let row = &body["positions"].as_array().expect("positions")[0];
    // 1100 USD at 1.10 per euro.
    assert_eq!(row["value"], json!("1000"));
    // The account's own figures stay in dollars.
    assert_eq!(row["cost_basis"], json!("1000"));
    assert_eq!(row["unrealised"], json!("100"));
    near(&row["weight_percent"], "100", "0.0001");
    near(&row["day_change_percent"], "10", "0.0001");
    near(&row["day_change_value"], "90.9090", "0.0001");
}

#[tokio::test]
async fn a_foreign_instrument_in_a_euro_account_keeps_its_basis_in_euro() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let portfolio = portfolio(&app, &cookie, "Home").await;
    let account = account(&app, &cookie, &portfolio, "EUR").await;
    let stock = book_steps::instrument(&app, "Acme", InstrumentKind::Stock, "USD").await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        book_steps::deposit(account, "2026-11-24", "2000"),
    )
    .await;
    // Ten shares at 100 dollars, bought into a euro account at 0.9 euro per dollar.
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        json!({
            "account_id": account, "instrument_id": stock, "kind": "buy",
            "date": "2026-11-24", "quantity": "10", "price": "100",
            "currency": "USD", "fx_rate": "0.9",
        }),
    )
    .await;
    add_prices(
        &app,
        stock,
        "USD",
        &[("2026-11-24", "100"), ("2026-11-25", "110")],
    )
    .await;
    add_fx(
        &app,
        "USD",
        &[("2026-11-24", "1.10"), ("2026-11-25", "1.10")],
    )
    .await;

    let body = positions(&app, &cookie, &portfolio).await;

    let row = &body["positions"].as_array().expect("positions")[0];
    // The basis and the gain are euro figures even though the price is in dollars.
    assert_eq!(row["account_currency"], json!("EUR"));
    assert_eq!(row["cost_basis"], json!("900"));
    assert_eq!(row["average_cost"], json!("90"));
    assert_eq!(row["unrealised"], json!("100"));
    // 90 euro a unit is 99 dollars at the day's rate.
    assert_eq!(row["average_cost_instrument"], json!("99"));
}

#[tokio::test]
async fn a_currency_move_is_part_of_the_day_change() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let portfolio = portfolio(&app, &cookie, "Home").await;
    let account = account(&app, &cookie, &portfolio, "USD").await;
    let stock = book_steps::instrument(&app, "Acme", InstrumentKind::Stock, "USD").await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        book_steps::deposit(account, "2026-11-24", "1000"),
    )
    .await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        json!({
            "account_id": account, "instrument_id": stock, "kind": "buy",
            "date": "2026-11-24", "quantity": "10", "price": "100",
        }),
    )
    .await;
    add_prices(
        &app,
        stock,
        "USD",
        &[("2026-11-24", "100"), ("2026-11-25", "110")],
    )
    .await;
    // The dollar strengthens from 1.20 to 1.00 per euro.
    add_fx(
        &app,
        "USD",
        &[("2026-11-24", "1.20"), ("2026-11-25", "1.00")],
    )
    .await;

    let body = positions(&app, &cookie, &portfolio).await;

    let row = &body["positions"].as_array().expect("positions")[0];
    // 1000 dollars were 833.33 euro; 1100 dollars are 1100 euro.
    near(&row["day_change_value"], "266.6666", "0.01");
    near(&row["day_change_percent"], "32", "0.0001");
}

#[tokio::test]
async fn a_buy_on_the_last_day_is_not_todays_price_move() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let portfolio = portfolio(&app, &cookie, "Home").await;
    let account = account(&app, &cookie, &portfolio, "EUR").await;
    let stock = book_steps::instrument(&app, "Nokia", InstrumentKind::Stock, "EUR").await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        book_steps::deposit(account, "2026-11-25", "1000"),
    )
    .await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        json!({
            "account_id": account, "instrument_id": stock, "kind": "buy",
            "date": "2026-11-25", "quantity": "10", "price": "50",
        }),
    )
    .await;
    add_prices(
        &app,
        stock,
        "EUR",
        &[("2026-11-24", "55"), ("2026-11-25", "60")],
    )
    .await;

    let body = positions(&app, &cookie, &portfolio).await;

    let row = &body["positions"].as_array().expect("positions")[0];
    assert_eq!(
        row["day_change_value"],
        json!("0"),
        "no units were held yesterday"
    );
    assert_eq!(row["day_change_percent"], json!(null));
}

#[tokio::test]
async fn an_unpriced_holding_is_named_and_left_out() {
    let f = fixture().await;
    let other = book_steps::instrument(&f.app, "Unpriced", InstrumentKind::Stock, "EUR").await;
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({
            "account_id": f.account, "instrument_id": other, "kind": "buy",
            "date": "2026-11-25", "quantity": "1", "price": "10",
        }),
    )
    .await;

    let body = positions(&f.app, &f.cookie, &f.portfolio).await;

    assert_eq!(body["positions"].as_array().expect("positions").len(), 1);
    assert_eq!(body["unpriced_instruments"], json!([other]));
}

#[tokio::test]
async fn a_holding_first_priced_today_is_not_named_unpriced() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let portfolio = portfolio(&app, &cookie, "Home").await;
    let account = account(&app, &cookie, &portfolio, "EUR").await;
    let stock = book_steps::instrument(&app, "Nokia", InstrumentKind::Stock, "EUR").await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        book_steps::deposit(account, "2026-11-24", "1000"),
    )
    .await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        json!({
            "account_id": account, "instrument_id": stock, "kind": "buy",
            "date": "2026-11-24", "quantity": "10", "price": "50",
        }),
    )
    .await;
    // The only stored price is today's, so yesterday's close was unknown.
    add_prices(&app, stock, "EUR", &[("2026-11-25", "60")]).await;

    let body = positions(&app, &cookie, &portfolio).await;

    let row = &body["positions"].as_array().expect("positions")[0];
    assert_eq!(row["value"], json!("600"));
    assert_eq!(
        row["day_change_value"],
        json!(null),
        "there is no close to compare"
    );
    assert_eq!(body["unpriced_instruments"], json!([]));
}

#[tokio::test]
async fn cash_without_a_rate_is_named() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let portfolio = portfolio(&app, &cookie, "Home").await;
    let account = account(&app, &cookie, &portfolio, "USD").await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        book_steps::deposit(account, "2026-11-24", "1000"),
    )
    .await;

    let body = positions(&app, &cookie, &portfolio).await;

    // No USD rate exists, so the account's cash counted as zero and is named.
    assert_eq!(body["positions"], json!([]));
    assert_eq!(body["total"], json!("0"));
    assert_eq!(body["unpriced_currencies"], json!(["USD"]));
}

#[tokio::test]
async fn a_viewer_may_read_and_a_stranger_may_not() {
    let h = household().await;
    let id = portfolio(&h.app, &h.admin, "Home").await;
    let path = format!("/api/portfolios/{id}/positions");

    let stranger = h.app.get(&path).cookie(&h.member).send().await;
    assert_eq!(stranger.status, StatusCode::NOT_FOUND);

    share(&h.app, &h.admin, &id, "member", "viewer").await;
    let viewer = h.app.get(&path).cookie(&h.member).send().await;
    assert_eq!(viewer.status, StatusCode::OK);
}
