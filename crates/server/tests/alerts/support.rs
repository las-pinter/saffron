//! The fixture the alert tests share: portfolios with a price history, the
//! helpers that drive the routes, and the imports the modules reuse.

pub(crate) use std::str::FromStr;

pub(crate) use crate::common;
pub(crate) use crate::common::{
    TestApp, book_steps,
    market_steps::add_prices,
    portfolio_steps::{household, portfolio, share},
};
pub(crate) use axum::http::{Method, StatusCode};
pub(crate) use jiff::SignedDuration;
pub(crate) use rust_decimal::Decimal;
pub(crate) use saffron_core::instrument::InstrumentKind;
pub(crate) use serde_json::{Value, json};

pub(crate) struct Fixture {
    pub(crate) app: TestApp,
    pub(crate) cookie: String,
    pub(crate) portfolio: Value,
    pub(crate) account: i64,
    pub(crate) stock: i64,
}

/// A portfolio with 500 euro spent on ten shares: the price of the 24th and the
/// 25th decide everything else.
pub(crate) async fn fixture(closes: &[(&str, &str)]) -> Fixture {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let portfolio = portfolio(&app, &cookie, "Home").await;
    let account = book_steps::account(
        &app,
        &cookie,
        &portfolio,
        json!({ "name": "Book", "kind": "book_entry", "currency": "EUR" }),
    )
    .await;
    let stock = book_steps::instrument(&app, "Nokia", InstrumentKind::Stock, "EUR").await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        book_steps::deposit(account, "2026-11-24", "500"),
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
    add_prices(&app, stock, "EUR", closes).await;
    quiet_risk_levels(&app).await;
    Fixture {
        app,
        cookie,
        portfolio,
        account,
        stock,
    }
}

/// Switches off the risk-level rule every portfolio starts with: a one-stock
/// portfolio is red on most figures, and these tests count other rules' alerts.
/// The risk-level tests switch it back on.
pub(crate) async fn quiet_risk_levels(app: &TestApp) {
    set_risk_levels(app, false).await;
}

/// Switches the starting risk-level rules on or off.
pub(crate) async fn set_risk_levels(app: &TestApp, enabled: bool) {
    sqlx::query("UPDATE alert_rules SET enabled = ? WHERE kind = 'risk_level'")
        .bind(i64::from(enabled))
        .execute(&app.state.pool)
        .await
        .expect("the risk-level rules");
}

/// Ten shares that held 1000 euro on the 24th and 600 on the 25th.
pub(crate) async fn fall() -> Fixture {
    fixture(&[("2026-11-24", "100"), ("2026-11-25", "60")]).await
}

/// Ten shares that rose from 55 to 60, with 500 euro of cash beside them.
pub(crate) async fn growth() -> Fixture {
    fixture(&[("2026-11-24", "55"), ("2026-11-25", "60")]).await
}

pub(crate) fn path(f: &Fixture, tail: &str) -> String {
    format!("/api/portfolios/{}{tail}", f.portfolio)
}

pub(crate) async fn create(f: &Fixture, body: Value) -> common::Reply {
    f.app
        .post(&path(f, "/alerts/rules"))
        .cookie(&f.cookie)
        .json(body)
        .send()
        .await
}

/// Creates a rule and returns its view.
pub(crate) async fn rule(f: &Fixture, body: Value) -> Value {
    let reply = create(f, body).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()
}

pub(crate) async fn run(f: &Fixture) -> Vec<Value> {
    let reply = f
        .app
        .post(&path(f, "/alerts/run"))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json().as_array().expect("alerts are a list").clone()
}

pub(crate) async fn inbox(f: &Fixture) -> Vec<Value> {
    let reply = f
        .app
        .get(&path(f, "/alerts"))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json().as_array().expect("alerts are a list").clone()
}

pub(crate) fn dec(value: &Value) -> Decimal {
    Decimal::from_str(value.as_str().expect("decimal text")).expect("a decimal")
}

pub(crate) fn near(value: &Value, expected: &str, within: &str) {
    let expected = Decimal::from_str(expected).expect("decimal");
    let within = Decimal::from_str(within).expect("decimal");
    let difference = (dec(value) - expected).abs();
    assert!(
        difference <= within,
        "{value} is not within {within} of {expected}"
    );
}

pub(crate) async fn unread(f: &Fixture) -> i64 {
    let reply = f
        .app
        .get(&path(f, "/alerts/unread"))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()["count"].as_i64().expect("a count")
}
