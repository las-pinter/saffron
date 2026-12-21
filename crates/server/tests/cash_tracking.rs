//! An account's cash setting over HTTP: off by default, so the value is the
//! holdings; turned on, the account's cash counts again; refused where cash is
//! all an account holds; and never read by the equity savings tax.

mod common;

use axum::http::{Method, StatusCode};
use common::{TestApp, book_steps, market_steps::add_prices, portfolio_steps::portfolio};
use saffron_core::instrument::InstrumentKind;
use serde_json::{Value, json};

struct Fixture {
    app: TestApp,
    cookie: String,
    portfolio: Value,
    account: i64,
}

/// A book-entry account created without the setting: 1,000 deposited, 10
/// units bought at 50, closing at 55 and then 60.
async fn fixture() -> Fixture {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let portfolio = portfolio(&app, &cookie, "Home").await;
    let account = book_steps::account(
        &app,
        &cookie,
        &portfolio,
        json!({ "name": "Book", "kind": "book_entry" }),
    )
    .await;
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
    }
}

async fn total(f: &Fixture) -> Value {
    let reply = f
        .app
        .get(&format!("/api/portfolios/{}/positions", f.portfolio))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()["total"].clone()
}

async fn patch(f: &Fixture, account: i64, body: Value) -> (StatusCode, Value) {
    let reply = f
        .app
        .call(
            Method::PATCH,
            &format!("/api/portfolios/{}/accounts/{account}", f.portfolio),
        )
        .cookie(&f.cookie)
        .json(body)
        .send()
        .await;
    (reply.status, reply.json())
}

async fn create(f: &Fixture, body: Value) -> (StatusCode, Value) {
    let reply = f
        .app
        .post(&format!("/api/portfolios/{}/accounts", f.portfolio))
        .cookie(&f.cookie)
        .json(body)
        .send()
        .await;
    (reply.status, reply.json())
}

#[tokio::test]
async fn a_new_account_is_worth_its_holdings_alone() {
    let f = fixture().await;

    let total = total(&f).await;

    // Ten units at 60; the 500 of cash left after the buy does not count.
    assert_eq!(total, json!("600"));
}

#[tokio::test]
async fn turning_the_setting_on_counts_the_cash_and_is_audited() {
    let f = fixture().await;

    let (status, view) = patch(&f, f.account, json!({ "tracks_cash": true })).await;

    assert_eq!(status, StatusCode::OK, "{view:?}");
    assert_eq!(view["tracks_cash"], json!(true));
    assert_eq!(view["name"], json!("Book"), "the name is kept");
    assert_eq!(total(&f).await, json!("1100"));
    let actions: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT action, detail FROM audit_log WHERE action LIKE 'account.%'")
            .fetch_all(&f.app.state.pool)
            .await
            .expect("audit rows");
    assert!(
        actions.contains(&(
            "account.tracks_cash".to_owned(),
            Some(r#"{"tracks_cash":true}"#.to_owned())
        )),
        "{actions:?}"
    );
}

#[tokio::test]
async fn one_request_can_rename_and_change_the_setting() {
    let f = fixture().await;

    let (status, view) = patch(
        &f,
        f.account,
        json!({ "name": "Nordnet", "tracks_cash": true }),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{view:?}");
    assert_eq!(view["name"], json!("Nordnet"));
    assert_eq!(view["tracks_cash"], json!(true));
}

#[tokio::test]
async fn an_empty_change_is_refused() {
    let f = fixture().await;

    let (status, view) = patch(&f, f.account, json!({})).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(view["error"], json!("nothing_to_change"));
}

#[tokio::test]
async fn a_savings_account_always_counts_its_cash() {
    let f = fixture().await;
    let (status, savings) = create(&f, json!({ "name": "Savings", "kind": "savings" })).await;
    assert_eq!(status, StatusCode::CREATED, "{savings:?}");
    let id = savings["id"].as_i64().expect("account id");

    let (refused, error) = patch(&f, id, json!({ "tracks_cash": false })).await;

    assert_eq!(savings["tracks_cash"], json!(true));
    assert_eq!(refused, StatusCode::BAD_REQUEST);
    assert_eq!(error["error"], json!("cash_always_counts"));
}

#[tokio::test]
async fn a_cash_account_cannot_be_created_with_its_cash_uncounted() {
    let f = fixture().await;

    let (status, error) = create(
        &f,
        json!({ "name": "Wallet", "kind": "cash", "tracks_cash": false }),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(error["error"], json!("cash_always_counts"));
}

#[tokio::test]
async fn an_account_can_be_created_with_its_cash_counted() {
    let f = fixture().await;

    let (status, view) = create(
        &f,
        json!({ "name": "Broker", "kind": "book_entry", "tracks_cash": true }),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED, "{view:?}");
    assert_eq!(view["tracks_cash"], json!(true));
}

#[tokio::test]
async fn the_equity_savings_tax_ignores_the_setting() {
    let f = fixture().await;
    let (_, savings) = create(&f, json!({ "name": "OST", "kind": "equity_savings" })).await;
    let savings = savings["id"].as_i64().expect("account id");
    let stock = book_steps::instrument(&f.app, "UPM", InstrumentKind::Stock, "EUR").await;
    for body in [
        book_steps::deposit(savings, "2020-01-01", "10000"),
        json!({
            "account_id": savings, "instrument_id": stock, "kind": "buy",
            "date": "2020-01-02", "quantity": "100", "price": "100",
        }),
        json!({
            "account_id": savings, "kind": "withdrawal",
            "date": "2026-06-01", "amount": "1500",
        }),
    ] {
        book_steps::record(&f.app, &f.cookie, &f.portfolio, body).await;
    }
    add_prices(&f.app, stock, "EUR", &[("2026-06-01", "150")]).await;
    let estimate = || async {
        let reply = f
            .app
            .get(&format!("/api/portfolios/{}/tax?year=2026", f.portfolio))
            .cookie(&f.cookie)
            .send()
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        reply.json()
    };

    let off = estimate().await;
    patch(&f, savings, json!({ "tracks_cash": true })).await;
    let on = estimate().await;

    assert_eq!(off, on);
    assert_eq!(
        off["taxable_income"],
        json!("500"),
        "the profit share is taxed"
    );
}
