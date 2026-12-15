//! What selling would cost over HTTP: the marginal tax, the small-disposal
//! room, the lots, the conversions, and the refusals.

mod common;

use axum::http::StatusCode;
use common::{TestApp, book_steps, market_steps::add_fx, portfolio_steps::portfolio};
use jiff::SignedDuration;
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

/// A sell-cost request for `instrument` with the raw `query`.
async fn ask(f: &Fixture, instrument: i64, query: &str) -> (StatusCode, Value) {
    let reply = f
        .app
        .get(&format!(
            "/api/portfolios/{}/instruments/{instrument}/sell-cost?{query}",
            f.portfolio
        ))
        .cookie(&f.cookie)
        .send()
        .await;
    (reply.status, reply.json())
}

/// A sell-cost request for `quantity` units of the fixture's stock at `price`,
/// with `fee` when given.
async fn sell_cost(
    f: &Fixture,
    quantity: &str,
    price: &str,
    fee: Option<&str>,
) -> (StatusCode, Value) {
    let mut query = format!("account_id={}&quantity={quantity}&price={price}", f.account);
    if let Some(fee) = fee {
        query.push_str("&fee=");
        query.push_str(fee);
    }
    ask(f, f.stock, &query).await
}

/// A buy of `quantity` units of `instrument` at `price` in `account`.
async fn buy(f: &Fixture, account: i64, instrument: i64, quantity: &str, price: &str) {
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({
            "account_id": account, "instrument_id": instrument, "kind": "buy",
            "date": "2025-01-10", "quantity": quantity, "price": price,
        }),
    )
    .await;
}

#[tokio::test]
async fn a_sale_inside_the_thousand_euro_room_costs_nothing() {
    let f = fixture().await;
    buy(&f, f.account, f.stock, "10", "50").await;

    let (status, view) = sell_cost(&f, "6", "100", None).await;

    assert_eq!(status, StatusCode::OK, "{view:?}");
    assert_eq!(view["gross"], json!("600"));
    assert_eq!(view["actual_cost"], json!("300"));
    assert_eq!(view["deemed_cost"], json!("120"));
    assert_eq!(view["gain"], json!("300"));
    assert_eq!(view["rule"], json!("actual"));
    assert_eq!(view["tax"], json!("0"));
    assert_eq!(view["excluded"], json!(true));
    assert_eq!(view["room_before"], json!("1000"));
    assert_eq!(view["room_after"], json!("400"));
    // The fee was left out, so it counts as zero.
    assert_eq!(view["fee"], json!("0"));
    assert_eq!(view["lots"][0]["quantity"], json!("6"));
    assert_eq!(view["lots"][0]["unit_cost"], json!("50"));
}

#[tokio::test]
async fn a_sale_past_the_room_is_taxed_with_the_years_other_sale() {
    let f = fixture().await;
    for body in [
        json!({
            "account_id": f.account, "instrument_id": f.stock, "kind": "buy",
            "date": "2025-01-10", "quantity": "20", "price": "50",
        }),
        json!({
            "account_id": f.account, "instrument_id": f.stock, "kind": "sell",
            "date": "2026-02-01", "quantity": "6", "price": "100",
        }),
    ] {
        book_steps::record(&f.app, &f.cookie, &f.portfolio, body).await;
    }

    let (status, view) = sell_cost(&f, "6", "100", None).await;

    assert_eq!(status, StatusCode::OK, "{view:?}");
    assert_eq!(view["room_before"], json!("400"));
    assert_eq!(view["room_after"], json!("0"));
    assert_eq!(view["excluded"], json!(false));
    // Both sales' 300 euro gains are taxed at 30% once the year passes 1,000.
    assert_eq!(view["tax"], json!("180"));
}

#[tokio::test]
async fn a_sale_can_take_each_deduction_from_its_own_lot() {
    let f = fixture().await;
    for (date, price) in [("2010-01-10", "180"), ("2024-01-10", "900")] {
        book_steps::record(
            &f.app,
            &f.cookie,
            &f.portfolio,
            json!({
                "account_id": f.account, "instrument_id": f.stock, "kind": "buy",
                "date": date, "quantity": "1", "price": price,
            }),
        )
        .await;
    }

    let (status, view) = sell_cost(&f, "2", "1000", None).await;

    assert_eq!(status, StatusCode::OK, "{view:?}");
    // The cheap 2010 lot takes the 40% deemed cost; the costly 2024 lot its own
    // 900 actual cost: 600 + 100 of gain.
    assert_eq!(view["rule"], json!("mixed"));
    assert_eq!(view["gain"], json!("700"));
    assert_eq!(view["tax"], json!("210"));
}

#[tokio::test]
async fn a_skipped_sale_does_not_shrink_the_room() {
    let f = fixture().await;
    let bond = book_steps::instrument(&f.app, "BOND", InstrumentKind::Bond, "EUR").await;
    for body in [
        json!({
            "account_id": f.account, "instrument_id": bond, "kind": "buy",
            "date": "2025-01-10", "quantity": "10", "price": "100",
        }),
        json!({
            "account_id": f.account, "instrument_id": bond, "kind": "sell",
            "date": "2026-02-01", "quantity": "10", "price": "120",
        }),
    ] {
        book_steps::record(&f.app, &f.cookie, &f.portfolio, body).await;
    }
    buy(&f, f.account, f.stock, "10", "50").await;

    let (status, view) = sell_cost(&f, "6", "100", None).await;

    assert_eq!(status, StatusCode::OK, "{view:?}");
    // The estimate leaves the 1,200 euro bond sale out, so it uses no room.
    assert_eq!(view["room_before"], json!("1000"));
    assert_eq!(view["room_after"], json!("400"));
    assert_eq!(view["tax"], json!("0"));
}

#[tokio::test]
async fn a_sale_of_more_units_than_held_is_refused() {
    let f = fixture().await;
    buy(&f, f.account, f.stock, "4", "50").await;

    let (status, view) = sell_cost(&f, "6", "100", None).await;

    assert_eq!(status, StatusCode::CONFLICT, "{view:?}");
    assert_eq!(view["error"], json!("not_enough_units"));
}

#[tokio::test]
async fn a_sale_of_an_instrument_the_account_does_not_hold_is_refused() {
    let f = fixture().await;

    let (status, view) = sell_cost(&f, "1", "100", None).await;

    assert_eq!(status, StatusCode::CONFLICT, "{view:?}");
    assert_eq!(view["error"], json!("not_held"));
}

#[tokio::test]
async fn a_deemed_cost_can_be_the_better_deduction() {
    let f = fixture().await;
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({
            "account_id": f.account, "instrument_id": f.stock, "kind": "buy",
            "date": "2010-01-10", "quantity": "2", "price": "180",
        }),
    )
    .await;

    let (status, view) = sell_cost(&f, "2", "1000", None).await;

    assert_eq!(status, StatusCode::OK, "{view:?}");
    // Sixteen years held: 40% of 2,000 is 800, more than the 360 actually paid.
    assert_eq!(view["rule"], json!("deemed"));
    assert_eq!(view["deemed_cost"], json!("800"));
    assert_eq!(view["actual_cost"], json!("360"));
    assert_eq!(view["gain"], json!("1200"));
    assert_eq!(view["excluded"], json!(false));
    assert_eq!(view["tax"], json!("360"));
}

#[tokio::test]
async fn the_sale_consumes_the_oldest_lots_first() {
    let f = fixture().await;
    for (date, quantity, price) in [("2010-01-10", "3", "100"), ("2024-01-10", "5", "200")] {
        book_steps::record(
            &f.app,
            &f.cookie,
            &f.portfolio,
            json!({
                "account_id": f.account, "instrument_id": f.stock, "kind": "buy",
                "date": date, "quantity": quantity, "price": price,
            }),
        )
        .await;
    }

    let (status, view) = sell_cost(&f, "6", "250", None).await;

    assert_eq!(status, StatusCode::OK, "{view:?}");
    assert_eq!(view["lots"][0]["acquired"], json!("2010-01-10"));
    assert_eq!(view["lots"][0]["quantity"], json!("3"));
    assert_eq!(view["lots"][0]["unit_cost"], json!("100"));
    assert_eq!(view["lots"][1]["acquired"], json!("2024-01-10"));
    assert_eq!(view["lots"][1]["quantity"], json!("3"));
    assert_eq!(view["lots"][1]["unit_cost"], json!("200"));
    assert_eq!(view["actual_cost"], json!("900"));
}

#[tokio::test]
async fn a_sale_inside_an_equity_savings_account_is_outside_the_estimate() {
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
            "date": "2020-01-01", "amount": "10000",
        }),
    )
    .await;
    buy(&f, savings, f.stock, "10", "100").await;

    let (status, view) = ask(
        &f,
        f.stock,
        &format!("account_id={savings}&quantity=6&price=120"),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT, "{view:?}");
    assert_eq!(view["error"], json!("outside_estimate"));
}

#[tokio::test]
async fn a_bond_sale_is_outside_the_estimate() {
    let f = fixture().await;
    let bond = book_steps::instrument(&f.app, "BOND", InstrumentKind::Bond, "EUR").await;
    buy(&f, f.account, bond, "10", "100").await;

    let (status, view) = ask(
        &f,
        bond,
        &format!("account_id={}&quantity=5&price=110", f.account),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT, "{view:?}");
    assert_eq!(view["error"], json!("outside_estimate"));
}

#[tokio::test]
async fn a_dollar_account_converts_the_sales_amounts_to_euro() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let portfolio = portfolio(&app, &cookie, "Home").await;
    let account = book_steps::account(
        &app,
        &cookie,
        &portfolio,
        json!({ "name": "Dollars", "kind": "book_entry", "currency": "USD" }),
    )
    .await;
    let stock = book_steps::instrument(&app, "ACME", InstrumentKind::Stock, "USD").await;
    let f = Fixture {
        app,
        cookie,
        portfolio,
        account,
        stock,
    };
    buy(&f, f.account, f.stock, "10", "50").await;
    add_fx(
        &f.app,
        "USD",
        &[("2025-01-10", "1.10"), ("2026-11-25", "1.25")],
    )
    .await;

    let (status, view) = sell_cost(&f, "6", "100", None).await;

    assert_eq!(status, StatusCode::OK, "{view:?}");
    assert_eq!(view["currency"], json!("EUR"));
    // 100 dollars at 1.25 per euro, and the sale's 600 dollars.
    assert_eq!(view["price"], json!("80"));
    assert_eq!(view["gross"], json!("480"));
    // The lot's 50-dollar cost converts at its own day's 1.10 rate.
    assert_eq!(view["actual_cost"], json!("272.73"));
    assert_eq!(view["gain"], json!("207.27"));
    assert_eq!(view["room_after"], json!("520"));

    let (status, view) = sell_cost(&f, "6", "100", Some("10")).await;

    assert_eq!(status, StatusCode::OK, "{view:?}");
    // The 10-dollar fee is 8 euro; it lowers the gain, not the room.
    assert_eq!(view["fee"], json!("8"));
    assert_eq!(view["gain"], json!("199.27"));
    assert_eq!(view["room_after"], json!("520"));
}

#[tokio::test]
async fn a_unit_price_in_euro_rounds_to_cents() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let portfolio = portfolio(&app, &cookie, "Home").await;
    let account = book_steps::account(
        &app,
        &cookie,
        &portfolio,
        json!({ "name": "Dollars", "kind": "book_entry", "currency": "USD" }),
    )
    .await;
    let stock = book_steps::instrument(&app, "ACME", InstrumentKind::Stock, "USD").await;
    let f = Fixture {
        app,
        cookie,
        portfolio,
        account,
        stock,
    };
    buy(&f, f.account, f.stock, "10", "50").await;
    // 100 dollars at 1.10 per euro does not divide evenly into cents.
    add_fx(
        &f.app,
        "USD",
        &[("2025-01-10", "1.10"), ("2026-11-25", "1.10")],
    )
    .await;

    let (status, view) = sell_cost(&f, "6", "100", None).await;

    assert_eq!(status, StatusCode::OK, "{view:?}");
    assert_eq!(view["price"], json!("90.91"));
}

#[tokio::test]
async fn a_sale_without_the_days_rate_is_refused() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let portfolio = portfolio(&app, &cookie, "Home").await;
    let account = book_steps::account(
        &app,
        &cookie,
        &portfolio,
        json!({ "name": "Dollars", "kind": "book_entry", "currency": "USD" }),
    )
    .await;
    let stock = book_steps::instrument(&app, "ACME", InstrumentKind::Stock, "USD").await;
    let f = Fixture {
        app,
        cookie,
        portfolio,
        account,
        stock,
    };
    buy(&f, f.account, f.stock, "10", "50").await;

    let (status, view) = sell_cost(&f, "6", "100", None).await;

    assert_eq!(status, StatusCode::CONFLICT, "{view:?}");
    assert_eq!(view["error"], json!("fx_missing"));
}

#[tokio::test]
async fn a_sale_without_its_quantity_or_price_is_refused() {
    let f = fixture().await;
    for query in [
        format!("account_id={}", f.account),
        format!("account_id={}&quantity=1", f.account),
    ] {
        let (status, view) = ask(&f, f.stock, &query).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{view:?}");
        assert_eq!(view["error"], json!("invalid_sale"));
    }
}

#[tokio::test]
async fn a_negative_amount_is_refused() {
    let f = fixture().await;
    for query in [
        format!("account_id={}&quantity=0&price=1", f.account),
        format!("account_id={}&quantity=1&price=-1", f.account),
        format!("account_id={}&quantity=1&price=1&fee=-1", f.account),
    ] {
        let (status, view) = ask(&f, f.stock, &query).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{view:?}");
        assert_eq!(view["error"], json!("invalid_sale"));
    }
}

#[tokio::test]
async fn a_missing_account_id_is_not_a_malformed_one() {
    let f = fixture().await;
    let (status, view) = ask(&f, f.stock, "quantity=1&price=1").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{view:?}");
    assert_eq!(view["message"], json!("account_id is required"));
    let (status, view) = ask(&f, f.stock, "account_id=abc&quantity=1&price=1").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{view:?}");
    assert_eq!(view["message"], json!("account_id is not an id"));
}

#[tokio::test]
async fn a_sale_in_an_unknown_account_is_refused() {
    let f = fixture().await;
    let (status, view) = ask(&f, f.stock, "account_id=999999&quantity=1&price=1").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{view:?}");
    assert_eq!(view["error"], json!("not_found"));
}

#[tokio::test]
async fn an_amount_past_the_decimal_range_is_refused() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let portfolio = portfolio(&app, &cookie, "Home").await;
    let account = book_steps::account(
        &app,
        &cookie,
        &portfolio,
        json!({ "name": "Dollars", "kind": "book_entry", "currency": "USD" }),
    )
    .await;
    let stock = book_steps::instrument(&app, "ACME", InstrumentKind::Stock, "USD").await;
    let f = Fixture {
        app,
        cookie,
        portfolio,
        account,
        stock,
    };
    buy(&f, f.account, f.stock, "10", "50").await;
    // Two dollars per euro, so the largest fee overflows the conversion.
    add_fx(
        &f.app,
        "USD",
        &[("2025-01-10", "0.5"), ("2026-11-25", "0.5")],
    )
    .await;

    let (status, view) = sell_cost(&f, "6", "100", Some("79228162514264337593543950335")).await;

    assert_eq!(status, StatusCode::BAD_REQUEST, "{view:?}");
    assert_eq!(view["error"], json!("invalid_sale"));
}

#[tokio::test]
async fn other_capital_income_places_the_sale_in_the_34_percent_band() {
    let f = fixture().await;
    buy(&f, f.account, f.stock, "10", "50").await;

    let (status, view) = ask(
        &f,
        f.stock,
        &format!(
            "account_id={}&quantity=6&price=200&other_capital_income=30000",
            f.account
        ),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{view:?}");
    assert_eq!(view["gain"], json!("900"));
    assert_eq!(view["excluded"], json!(false));
    // The whole gain sits above the year's 30,000 band, so it pays 34%.
    assert_eq!(view["tax"], json!("306"));
}

#[tokio::test]
async fn a_negative_other_capital_income_is_refused() {
    let f = fixture().await;
    let (status, view) = ask(
        &f,
        f.stock,
        &format!(
            "account_id={}&quantity=1&price=1&other_capital_income=-1",
            f.account
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{view:?}");
    assert_eq!(view["error"], json!("invalid_other_income"));
}

#[tokio::test]
async fn a_run_day_outside_the_rule_years_is_refused() {
    let mut f = fixture().await;
    // 2026-11-25 plus 75 years lands past the last year the estimate accepts.
    f.app
        .advance(SignedDuration::from_secs(75 * 365 * 24 * 60 * 60));
    // The session signed in at the old clock has expired by the new one.
    let reply = f.app.login("admin", common::ADMIN_PASSWORD).await;
    f.cookie = reply.session_cookie().expect("a session");

    let (status, view) = sell_cost(&f, "1", "1", None).await;

    assert_eq!(status, StatusCode::BAD_REQUEST, "{view:?}");
    assert_eq!(view["error"], json!("invalid_year"));
}
