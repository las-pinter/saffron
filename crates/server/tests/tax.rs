//! The tax estimate over HTTP: a sale's deductions, a dividend's split, an
//! equity savings account's withdrawal, and the refusals.

mod common;

use axum::http::StatusCode;
use common::{
    TestApp, book_steps,
    market_steps::{add_fx, add_prices},
    portfolio_steps::portfolio,
};
use saffron_core::instrument::InstrumentKind;
use serde_json::{Value, json};

struct Fixture {
    app: TestApp,
    cookie: String,
    portfolio: Value,
    account: i64,
    stock: i64,
}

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
    let stock = book_steps::instrument(&app, "ACME", InstrumentKind::Stock, "EUR").await;
    Fixture {
        app,
        cookie,
        portfolio,
        account,
        stock,
    }
}

async fn estimate(f: &Fixture, query: &str) -> (StatusCode, Value) {
    let reply = f
        .app
        .get(&format!("/api/portfolios/{}/tax{query}", f.portfolio))
        .cookie(&f.cookie)
        .send()
        .await;
    (reply.status, reply.json())
}

#[tokio::test]
async fn a_sale_reports_the_actual_cost_when_it_is_larger() {
    let f = fixture().await;
    for body in [
        json!({
            "account_id": f.account, "instrument_id": f.stock, "kind": "buy",
            "date": "2020-01-10", "quantity": "100", "price": "10", "fee": "5",
        }),
        json!({
            "account_id": f.account, "instrument_id": f.stock, "kind": "buy",
            "date": "2021-03-01", "quantity": "50", "price": "14", "fee": "5",
        }),
        json!({
            "account_id": f.account, "instrument_id": f.stock, "kind": "sell",
            "date": "2026-05-10", "quantity": "120", "price": "20", "fee": "12",
        }),
    ] {
        book_steps::record(&f.app, &f.cookie, &f.portfolio, body).await;
    }
    let (status, view) = estimate(&f, "?year=2026").await;
    assert_eq!(status, StatusCode::OK, "{view:?}");
    let sale = &view["sales"][0];
    assert_eq!(sale["gross"], json!("2400"));
    assert_eq!(sale["actual_cost"], json!("1287"));
    assert_eq!(sale["deemed_cost"], json!("480"));
    assert_eq!(sale["gain"], json!("1101"));
    assert_eq!(sale["rule"], json!("actual"));
    assert_eq!(sale["instrument"], json!("ACME"));
    assert_eq!(sale["fee"], json!("12"));
    assert_eq!(view["rules_year"], json!(2026));
    assert_eq!(view["last_year"], json!(2100));
    assert_eq!(view["taxable_income"], json!("1101"));
    assert_eq!(view["tax"], json!("330.3"));
    assert_eq!(view["due"], json!("330.3"));
    assert_eq!(view["currency"], json!("EUR"));
}

#[tokio::test]
async fn a_finnish_dividend_withholds_its_tax() {
    let f = fixture().await;
    let nokia = book_steps::instrument(&f.app, "NOKIA.HE", InstrumentKind::Stock, "EUR").await;
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({
            "account_id": f.account, "instrument_id": nokia, "kind": "dividend",
            "date": "2026-06-01", "amount": "1000",
        }),
    )
    .await;
    let (status, view) = estimate(&f, "?year=2026").await;
    assert_eq!(status, StatusCode::OK, "{view:?}");
    let dividend = &view["dividends"][0];
    assert_eq!(dividend["gross"], json!("1000"));
    assert_eq!(dividend["taxable"], json!("850"));
    assert_eq!(dividend["withheld"], json!("255"));
    assert_eq!(dividend["source"], json!("finnish_listed"));
    assert_eq!(view["tax"], json!("255"));
    assert_eq!(view["due"], json!("0"));
}

#[tokio::test]
async fn a_foreign_dividend_shows_no_credit() {
    let f = fixture().await;
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({
            "account_id": f.account, "instrument_id": f.stock, "kind": "dividend",
            "date": "2026-06-01", "amount": "1000",
        }),
    )
    .await;
    let (status, view) = estimate(&f, "?year=2026").await;
    assert_eq!(status, StatusCode::OK, "{view:?}");
    assert_eq!(view["dividends"][0]["source"], json!("foreign_listed"));
    assert_eq!(view["dividends"][0]["withheld"], json!("0"));
    assert_eq!(view["due"], json!("255"));
    let notices = view["notices"].as_array().expect("notices");
    assert!(
        notices.iter().any(|notice| notice
            .as_str()
            .is_some_and(|text| text.contains("no credit"))),
        "{view:?}"
    );
}

#[tokio::test]
async fn an_equity_savings_withdrawal_taxes_the_profit_share() {
    let f = fixture().await;
    let savings = book_steps::account(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({ "name": "Savings", "kind": "equity_savings" }),
    )
    .await;
    let stock = book_steps::instrument(&f.app, "NOKIA", InstrumentKind::Stock, "EUR").await;
    for body in [
        json!({
            "account_id": savings, "kind": "deposit",
            "date": "2020-01-01", "amount": "10000",
        }),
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
    let (status, view) = estimate(&f, "?year=2026").await;
    assert_eq!(status, StatusCode::OK, "{view:?}");
    let withdrawal = view["ost"]
        .as_array()
        .expect("events")
        .iter()
        .find(|event| event["kind"] == json!("withdrawal"))
        .expect("the withdrawal");
    assert_eq!(withdrawal["fair_value"], json!("15000"));
    assert_eq!(withdrawal["taxable"], json!("500"));
    assert_eq!(withdrawal["withheld"], json!("150"));
    assert_eq!(view["taxable_income"], json!("500"));
    assert_eq!(view["tax"], json!("150"));
    assert_eq!(view["due"], json!("0"));
    // A listed share inside the account is what the rules allow.
    let notices = view["notices"].as_array().expect("notices");
    assert!(
        notices.iter().all(|notice| !notice
            .as_str()
            .is_some_and(|text| text.contains("only listed shares"))),
        "{view:?}"
    );
}

#[tokio::test]
async fn a_withdrawal_without_a_price_is_refused() {
    let f = fixture().await;
    let savings = book_steps::account(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({ "name": "Savings", "kind": "equity_savings" }),
    )
    .await;
    let stock = book_steps::instrument(&f.app, "NOKIA", InstrumentKind::Stock, "EUR").await;
    for body in [
        json!({
            "account_id": savings, "kind": "deposit",
            "date": "2020-01-01", "amount": "10000",
        }),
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
    let (status, view) = estimate(&f, "?year=2026").await;
    assert_eq!(status, StatusCode::CONFLICT, "{view:?}");
    assert_eq!(view["error"], json!("tax_needs_price"));
}

#[tokio::test]
async fn a_bad_year_or_other_income_is_refused() {
    let f = fixture().await;
    let (status, view) = estimate(&f, "?year=1800").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{view:?}");
    assert_eq!(view["error"], json!("invalid_year"));
    let (status, view) = estimate(&f, "?year=2025").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{view:?}");
    assert_eq!(view["error"], json!("invalid_year"));
    let (status, view) = estimate(&f, "?other_capital_income=-5").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{view:?}");
    assert_eq!(view["error"], json!("invalid_other_income"));
}

#[tokio::test]
async fn a_sale_inside_an_equity_savings_account_is_not_a_disposal() {
    let f = fixture().await;
    let savings = book_steps::account(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({ "name": "Savings", "kind": "equity_savings" }),
    )
    .await;
    let stock = book_steps::instrument(&f.app, "NOKIA", InstrumentKind::Stock, "EUR").await;
    for body in [
        json!({
            "account_id": savings, "kind": "deposit",
            "date": "2020-01-01", "amount": "10000",
        }),
        json!({
            "account_id": savings, "instrument_id": stock, "kind": "buy",
            "date": "2020-01-02", "quantity": "100", "price": "100",
        }),
        json!({
            "account_id": savings, "instrument_id": stock, "kind": "sell",
            "date": "2026-05-10", "quantity": "100", "price": "150",
        }),
        json!({
            "account_id": savings, "kind": "fee",
            "date": "2026-05-11", "amount": "2",
        }),
    ] {
        book_steps::record(&f.app, &f.cookie, &f.portfolio, body).await;
    }
    let (status, view) = estimate(&f, "?year=2026").await;
    assert_eq!(status, StatusCode::OK, "{view:?}");
    assert_eq!(view["sales"], json!([]));
    assert_eq!(view["taxable_income"], json!("0"));
    assert_eq!(view["tax"], json!("0"));
    let notices = view["notices"].as_array().expect("notices");
    for unwanted in ["outside this estimate", "Standalone fee"] {
        assert!(
            notices
                .iter()
                .all(|notice| !notice.as_str().is_some_and(|text| text.contains(unwanted))),
            "{unwanted} in {view:?}"
        );
    }
}

#[tokio::test]
async fn a_dividend_inside_an_equity_savings_account_is_not_taxed_on_receipt() {
    let f = fixture().await;
    let savings = book_steps::account(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({ "name": "Savings", "kind": "equity_savings" }),
    )
    .await;
    let nokia = book_steps::instrument(&f.app, "NOKIA.HE", InstrumentKind::Stock, "EUR").await;
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({
            "account_id": savings, "instrument_id": nokia, "kind": "dividend",
            "date": "2026-06-01", "amount": "1000",
        }),
    )
    .await;
    let (status, view) = estimate(&f, "?year=2026").await;
    assert_eq!(status, StatusCode::OK, "{view:?}");
    assert_eq!(view["dividends"], json!([]));
    assert_eq!(view["tax"], json!("0"));
}

#[tokio::test]
async fn a_later_same_day_row_stays_out_of_the_fair_value() {
    let f = fixture().await;
    let savings = book_steps::account(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({ "name": "Savings", "kind": "equity_savings" }),
    )
    .await;
    let stock = book_steps::instrument(&f.app, "NOKIA", InstrumentKind::Stock, "EUR").await;
    for body in [
        json!({
            "account_id": savings, "kind": "deposit",
            "date": "2020-01-01", "amount": "10000",
        }),
        json!({
            "account_id": savings, "instrument_id": stock, "kind": "buy",
            "date": "2020-01-02", "quantity": "100", "price": "100",
        }),
        json!({
            "account_id": savings, "kind": "withdrawal",
            "date": "2026-06-01", "amount": "1500",
        }),
        json!({
            "account_id": savings, "kind": "deposit",
            "date": "2026-06-01", "amount": "1000",
        }),
    ] {
        book_steps::record(&f.app, &f.cookie, &f.portfolio, body).await;
    }
    add_prices(&f.app, stock, "EUR", &[("2026-06-01", "150")]).await;
    let (status, view) = estimate(&f, "?year=2026").await;
    assert_eq!(status, StatusCode::OK, "{view:?}");
    let withdrawal = view["ost"]
        .as_array()
        .expect("events")
        .iter()
        .find(|event| event["kind"] == json!("withdrawal"))
        .expect("the withdrawal");
    assert_eq!(withdrawal["fair_value"], json!("15000"));
    assert_eq!(withdrawal["taxable"], json!("500"));
}

#[tokio::test]
async fn a_foreign_currency_cost_is_converted_at_its_purchase_day() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let portfolio = common::portfolio_steps::create(
        &app,
        &cookie,
        json!({ "name": "US", "base_currency": "USD" }),
    )
    .await
    .json()["id"]
        .clone();
    let account = book_steps::account(
        &app,
        &cookie,
        &portfolio,
        json!({ "name": "US", "kind": "book_entry", "currency": "USD" }),
    )
    .await;
    let stock = book_steps::instrument(&app, "ACME", InstrumentKind::Stock, "USD").await;
    for body in [
        json!({
            "account_id": account, "instrument_id": stock, "kind": "buy",
            "date": "2020-01-10", "quantity": "100", "price": "10",
        }),
        json!({
            "account_id": account, "instrument_id": stock, "kind": "sell",
            "date": "2026-05-10", "quantity": "100", "price": "20",
        }),
    ] {
        book_steps::record(&app, &cookie, &portfolio, body).await;
    }
    add_fx(
        &app,
        "USD",
        &[("2020-01-10", "1.10"), ("2026-05-10", "1.20")],
    )
    .await;
    let f = Fixture {
        app,
        cookie,
        portfolio,
        account,
        stock,
    };
    let (status, view) = estimate(&f, "?year=2026").await;
    assert_eq!(status, StatusCode::OK, "{view:?}");
    assert_eq!(view["currency"], json!("EUR"));
    assert_eq!(view["sales"][0]["gross"], json!("1666.67"));
    assert_eq!(view["sales"][0]["actual_cost"], json!("909.09"));
    assert_eq!(view["sales"][0]["gain"], json!("757.58"));
    assert_eq!(view["tax"], json!("227.27"));
}

#[tokio::test]
async fn the_response_names_the_whole_taxpayer_limit() {
    let f = fixture().await;
    let (status, view) = estimate(&f, "?year=2026").await;
    assert_eq!(status, StatusCode::OK, "{view:?}");
    let notices = view["notices"].as_array().expect("notices");
    assert!(
        notices.iter().any(|notice| notice
            .as_str()
            .is_some_and(|text| text.contains("whole taxpayer"))),
        "{view:?}"
    );
}

#[tokio::test]
async fn a_redundant_fx_rate_does_not_change_the_gross() {
    let f = fixture().await;
    let nokia = book_steps::instrument(&f.app, "NOKIA.HE", InstrumentKind::Stock, "EUR").await;
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({
            "account_id": f.account, "instrument_id": nokia, "kind": "dividend",
            "date": "2026-06-01", "amount": "1000", "currency": "EUR", "fx_rate": "2",
        }),
    )
    .await;
    let (status, view) = estimate(&f, "?year=2026").await;
    assert_eq!(status, StatusCode::OK, "{view:?}");
    assert_eq!(view["dividends"][0]["gross"], json!("1000"));
    assert_eq!(view["dividends"][0]["taxable"], json!("850"));
}

#[tokio::test]
async fn a_valid_other_capital_income_places_the_band() {
    let f = fixture().await;
    let nokia = book_steps::instrument(&f.app, "NOKIA.HE", InstrumentKind::Stock, "EUR").await;
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({
            "account_id": f.account, "instrument_id": nokia, "kind": "dividend",
            "date": "2026-06-01", "amount": "1000",
        }),
    )
    .await;
    let (status, view) = estimate(&f, "?year=2026&other_capital_income=35000").await;
    assert_eq!(status, StatusCode::OK, "{view:?}");
    assert_eq!(view["other_capital_income"], json!("35000"));
    assert_eq!(view["taxable_income"], json!("850"));
    assert_eq!(view["tax"], json!("289"));
    assert_eq!(view["due"], json!("34"));
}

#[tokio::test]
async fn an_etf_distribution_is_capital_income_in_full() {
    let f = fixture().await;
    let etf = book_steps::instrument(&f.app, "IWDA", InstrumentKind::Etf, "EUR").await;
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({
            "account_id": f.account, "instrument_id": etf, "kind": "dividend",
            "date": "2026-06-01", "amount": "200",
        }),
    )
    .await;
    let (status, view) = estimate(&f, "?year=2026").await;
    assert_eq!(status, StatusCode::OK, "{view:?}");
    assert_eq!(view["dividends"][0]["source"], json!("fund"));
    assert_eq!(view["dividends"][0]["taxable"], json!("200"));
    assert_eq!(view["dividends"][0]["withheld"], json!("60"));
    assert_eq!(view["tax"], json!("60"));
}

#[tokio::test]
async fn a_bond_is_outside_the_estimate_with_a_notice() {
    let f = fixture().await;
    let bond = book_steps::instrument(&f.app, "BOND", InstrumentKind::Bond, "EUR").await;
    for body in [
        json!({
            "account_id": f.account, "instrument_id": bond, "kind": "buy",
            "date": "2025-01-10", "quantity": "10", "price": "100",
        }),
        json!({
            "account_id": f.account, "instrument_id": bond, "kind": "sell",
            "date": "2026-05-10", "quantity": "10", "price": "110",
        }),
        json!({
            "account_id": f.account, "instrument_id": bond, "kind": "dividend",
            "date": "2026-06-01", "amount": "50",
        }),
        json!({
            "account_id": f.account, "kind": "fee",
            "date": "2026-06-02", "amount": "5",
        }),
    ] {
        book_steps::record(&f.app, &f.cookie, &f.portfolio, body).await;
    }
    let (status, view) = estimate(&f, "?year=2026").await;
    assert_eq!(status, StatusCode::OK, "{view:?}");
    assert_eq!(view["sales"], json!([]));
    assert_eq!(view["dividends"], json!([]));
    let notices = view["notices"].as_array().expect("notices");
    assert!(
        notices.iter().any(|notice| notice
            .as_str()
            .is_some_and(|text| text.contains("outside this estimate"))),
        "{view:?}"
    );
    assert!(
        notices.iter().any(|notice| notice
            .as_str()
            .is_some_and(|text| text.contains("Standalone fee"))),
        "{view:?}"
    );
}

#[tokio::test]
async fn a_profitable_close_taxes_the_accounts_profit() {
    let f = fixture().await;
    let savings = book_steps::account(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({ "name": "Savings", "kind": "equity_savings" }),
    )
    .await;
    let stock = book_steps::instrument(&f.app, "NOKIA", InstrumentKind::Stock, "EUR").await;
    for body in [
        json!({
            "account_id": savings, "kind": "deposit",
            "date": "2020-01-01", "amount": "10000",
        }),
        json!({
            "account_id": savings, "instrument_id": stock, "kind": "buy",
            "date": "2020-01-02", "quantity": "100", "price": "100",
        }),
    ] {
        book_steps::record(&f.app, &f.cookie, &f.portfolio, body).await;
    }
    add_prices(&f.app, stock, "EUR", &[("2026-01-02", "120")]).await;
    let reply = f
        .app
        .post(&format!(
            "/api/portfolios/{}/accounts/{savings}/close",
            f.portfolio
        ))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let (status, view) = estimate(&f, "?year=2026").await;
    assert_eq!(status, StatusCode::OK, "{view:?}");
    let close = view["ost"]
        .as_array()
        .expect("events")
        .iter()
        .find(|event| event["kind"] == json!("close"))
        .expect("the close");
    assert_eq!(close["fair_value"], json!("12000"));
    assert_eq!(close["taxable"], json!("2000"));
    assert_eq!(view["tax"], json!("600"));
    assert_eq!(view["due"], json!("0"));
}

#[tokio::test]
async fn a_losing_close_deducts_the_accounts_loss() {
    let f = fixture().await;
    let savings = book_steps::account(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({ "name": "Savings", "kind": "equity_savings" }),
    )
    .await;
    let stock = book_steps::instrument(&f.app, "NOKIA", InstrumentKind::Stock, "EUR").await;
    for body in [
        json!({
            "account_id": savings, "kind": "deposit",
            "date": "2020-01-01", "amount": "10000",
        }),
        json!({
            "account_id": savings, "instrument_id": stock, "kind": "buy",
            "date": "2020-01-02", "quantity": "100", "price": "100",
        }),
    ] {
        book_steps::record(&f.app, &f.cookie, &f.portfolio, body).await;
    }
    add_prices(&f.app, stock, "EUR", &[("2026-01-02", "90")]).await;
    let reply = f
        .app
        .post(&format!(
            "/api/portfolios/{}/accounts/{savings}/close",
            f.portfolio
        ))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let (status, view) = estimate(&f, "?year=2026").await;
    assert_eq!(status, StatusCode::OK, "{view:?}");
    assert_eq!(view["losses"], json!("1000"));
    assert_eq!(view["loss_carry_out"], json!("1000"));
    assert_eq!(view["tax"], json!("0"));
}

#[tokio::test]
async fn a_transfer_into_an_equity_savings_account_is_refused() {
    let f = fixture().await;
    let savings = book_steps::account(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({ "name": "Savings", "kind": "equity_savings" }),
    )
    .await;
    let stock = book_steps::instrument(&f.app, "NOKIA", InstrumentKind::Stock, "EUR").await;
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({
            "account_id": f.account, "instrument_id": stock, "kind": "buy",
            "date": "2020-01-02", "quantity": "10", "price": "100",
        }),
    )
    .await;
    let reply = f
        .app
        .post(&format!("/api/portfolios/{}/transactions", f.portfolio))
        .cookie(&f.cookie)
        .json(json!({
            "account_id": savings, "instrument_id": stock, "kind": "transfer_in",
            "date": "2026-05-10", "quantity": "10", "price": "100",
        }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{:?}", reply.json());
    assert_eq!(reply.json()["error"], json!("invalid_transaction"));
}

#[tokio::test]
async fn a_missing_rate_is_refused() {
    let f = fixture().await;
    let account = book_steps::account(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({ "name": "US", "kind": "book_entry", "currency": "USD" }),
    )
    .await;
    let stock = book_steps::instrument(&f.app, "USCO", InstrumentKind::Stock, "USD").await;
    for body in [
        json!({
            "account_id": account, "instrument_id": stock, "kind": "buy",
            "date": "2020-01-10", "quantity": "100", "price": "10",
        }),
        json!({
            "account_id": account, "instrument_id": stock, "kind": "sell",
            "date": "2026-05-10", "quantity": "100", "price": "20",
        }),
    ] {
        book_steps::record(&f.app, &f.cookie, &f.portfolio, body).await;
    }
    let (status, view) = estimate(&f, "?year=2026").await;
    assert_eq!(status, StatusCode::CONFLICT, "{view:?}");
    assert_eq!(view["error"], json!("fx_missing"));
}

#[tokio::test]
async fn a_later_year_says_which_rules_it_applies() {
    let f = fixture().await;
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({
            "account_id": f.account, "instrument_id": f.stock, "kind": "buy",
            "date": "2020-01-10", "quantity": "100", "price": "10",
        }),
    )
    .await;
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({
            "account_id": f.account, "instrument_id": f.stock, "kind": "sell",
            "date": "2026-05-10", "quantity": "100", "price": "20",
        }),
    )
    .await;
    let (status, view) = estimate(&f, "?year=2027").await;
    assert_eq!(status, StatusCode::OK, "{view:?}");
    let notices = view["notices"].as_array().expect("notices");
    assert!(
        notices.iter().any(|notice| notice
            .as_str()
            .is_some_and(|text| text.contains("applied to 2027"))),
        "{view:?}"
    );
}

#[tokio::test]
async fn a_transfer_out_of_an_equity_savings_account_is_refused() {
    let f = fixture().await;
    let savings = book_steps::account(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({ "name": "Savings", "kind": "equity_savings" }),
    )
    .await;
    let stock = book_steps::instrument(&f.app, "NOKIA", InstrumentKind::Stock, "EUR").await;
    let reply = f
        .app
        .post(&format!("/api/portfolios/{}/transactions", f.portfolio))
        .cookie(&f.cookie)
        .json(json!({
            "account_id": savings, "instrument_id": stock, "kind": "transfer_out",
            "date": "2026-05-10", "quantity": "10", "price": "100",
        }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{:?}", reply.json());
    assert_eq!(reply.json()["error"], json!("invalid_transaction"));
}

#[tokio::test]
async fn a_closed_equity_savings_account_cannot_be_reopened() {
    let f = fixture().await;
    let savings = book_steps::account(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({ "name": "Savings", "kind": "equity_savings" }),
    )
    .await;
    let close = f
        .app
        .post(&format!(
            "/api/portfolios/{}/accounts/{savings}/close",
            f.portfolio
        ))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(close.status, StatusCode::OK, "{:?}", close.json());
    let reopen = f
        .app
        .post(&format!(
            "/api/portfolios/{}/accounts/{savings}/reopen",
            f.portfolio
        ))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reopen.status, StatusCode::CONFLICT, "{:?}", reopen.json());
    assert_eq!(reopen.json()["error"], json!("equity_savings_closed"));
}

#[tokio::test]
async fn reopening_an_open_equity_savings_account_is_a_no_op() {
    let f = fixture().await;
    let savings = book_steps::account(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({ "name": "Savings", "kind": "equity_savings" }),
    )
    .await;
    let reply = f
        .app
        .post(&format!(
            "/api/portfolios/{}/accounts/{savings}/reopen",
            f.portfolio
        ))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
}

#[tokio::test]
async fn a_close_without_a_price_is_refused() {
    let f = fixture().await;
    let savings = book_steps::account(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({ "name": "Savings", "kind": "equity_savings" }),
    )
    .await;
    let stock = book_steps::instrument(&f.app, "NOKIA", InstrumentKind::Stock, "EUR").await;
    for body in [
        json!({
            "account_id": savings, "kind": "deposit",
            "date": "2020-01-01", "amount": "10000",
        }),
        json!({
            "account_id": savings, "instrument_id": stock, "kind": "buy",
            "date": "2020-01-02", "quantity": "100", "price": "100",
        }),
    ] {
        book_steps::record(&f.app, &f.cookie, &f.portfolio, body).await;
    }
    let reply = f
        .app
        .post(&format!(
            "/api/portfolios/{}/accounts/{savings}/close",
            f.portfolio
        ))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let (status, view) = estimate(&f, "?year=2026").await;
    assert_eq!(status, StatusCode::CONFLICT, "{view:?}");
    assert_eq!(view["error"], json!("tax_needs_price"));
}

#[tokio::test]
async fn equity_savings_limits_are_noticed_not_refused() {
    let f = fixture().await;
    let first = book_steps::account(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({ "name": "First", "kind": "equity_savings" }),
    )
    .await;
    let second = book_steps::account(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({ "name": "Second", "kind": "equity_savings" }),
    )
    .await;
    let fund = book_steps::instrument(&f.app, "OP-FUND", InstrumentKind::Fund, "EUR").await;
    for body in [
        json!({
            "account_id": first, "kind": "deposit",
            "date": "2026-01-05", "amount": "150000",
        }),
        json!({
            "account_id": second, "instrument_id": fund, "kind": "buy",
            "date": "2026-02-01", "quantity": "10", "price": "10",
        }),
    ] {
        book_steps::record(&f.app, &f.cookie, &f.portfolio, body).await;
    }
    let (status, view) = estimate(&f, "?year=2026").await;
    assert_eq!(status, StatusCode::OK, "{view:?}");
    let notices = view["notices"].as_array().expect("notices");
    for wanted in [
        "one open equity savings account",
        "only listed shares",
        "100,000 euro contributed-cash",
    ] {
        assert!(
            notices
                .iter()
                .any(|notice| notice.as_str().is_some_and(|text| text.contains(wanted))),
            "{wanted} missing from {view:?}"
        );
    }
}

#[tokio::test]
async fn a_deposit_past_the_limit_is_noticed_even_after_a_withdrawal() {
    let f = fixture().await;
    let savings = book_steps::account(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({ "name": "Savings", "kind": "equity_savings" }),
    )
    .await;
    for body in [
        json!({
            "account_id": savings, "kind": "deposit",
            "date": "2026-01-05", "amount": "120000",
        }),
        json!({
            "account_id": savings, "kind": "withdrawal",
            "date": "2026-06-01", "amount": "50000",
        }),
    ] {
        book_steps::record(&f.app, &f.cookie, &f.portfolio, body).await;
    }
    let (status, view) = estimate(&f, "?year=2026").await;
    assert_eq!(status, StatusCode::OK, "{view:?}");
    let notices = view["notices"].as_array().expect("notices");
    // The cap was crossed at the deposit; a later withdrawal does not undo it.
    assert!(
        notices.iter().any(|notice| notice
            .as_str()
            .is_some_and(|text| text.contains("contributed-cash"))),
        "{view:?}"
    );
}

#[tokio::test]
async fn a_principal_withdrawal_restores_the_equity_savings_room() {
    let f = fixture().await;
    let savings = book_steps::account(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({ "name": "Savings", "kind": "equity_savings" }),
    )
    .await;
    for body in [
        json!({
            "account_id": savings, "kind": "deposit",
            "date": "2026-01-05", "amount": "80000",
        }),
        json!({
            "account_id": savings, "kind": "withdrawal",
            "date": "2026-06-01", "amount": "20000",
        }),
        json!({
            "account_id": savings, "kind": "deposit",
            "date": "2026-09-01", "amount": "40000",
        }),
    ] {
        book_steps::record(&f.app, &f.cookie, &f.portfolio, body).await;
    }
    let (status, view) = estimate(&f, "?year=2026").await;
    assert_eq!(status, StatusCode::OK, "{view:?}");
    let notices = view["notices"].as_array().expect("notices");
    // 80,000 less the 20,000 principal withdrawal, then 40,000, sits on the limit.
    assert!(
        notices.iter().all(|notice| !notice
            .as_str()
            .is_some_and(|text| text.contains("contributed-cash"))),
        "{view:?}"
    );
}

#[tokio::test]
async fn a_contribution_limit_crossed_in_an_earlier_year_is_noticed() {
    let f = fixture().await;
    let savings = book_steps::account(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({ "name": "Savings", "kind": "equity_savings" }),
    )
    .await;
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({
            "account_id": savings, "kind": "deposit",
            "date": "2026-05-01", "amount": "120000",
        }),
    )
    .await;
    let (status, view) = estimate(&f, "?year=2027").await;
    assert_eq!(status, StatusCode::OK, "{view:?}");
    let notices = view["notices"].as_array().expect("notices");
    // The limit is lifetime: 2026's deposit still warns in 2027's estimate.
    assert!(
        notices.iter().any(|notice| notice
            .as_str()
            .is_some_and(|text| text.contains("contributed-cash"))),
        "{view:?}"
    );
}
