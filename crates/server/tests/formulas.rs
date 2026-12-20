//! The formula context builders over a real book: the one-year window, the
//! views they agree with, and the unavailable answers for missing data.

mod common;

use axum::http::StatusCode;
use common::{TestApp, book_steps, market_steps::add_prices, portfolio_steps::portfolio};
use rust_decimal::Decimal;
use saffron_core::formula::{Context, EvalError, Formula, Scope, Value};
use saffron_core::instrument::InstrumentKind;
use saffron_server::formulas::contexts;
use serde_json::{Value as Json, json};

struct Fixture {
    app: TestApp,
    cookie: String,
    portfolio: Json,
    account: i64,
    stock: i64,
}

/// A portfolio with 1000 EUR deposited before the one-year window, 10 shares
/// bought at 10 EUR, and a price of 20 EUR since 2026-10-01. Its one-year TWR
/// is 10 percent; a shorter window would see no gain.
async fn fixture() -> Fixture {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let portfolio = portfolio(&app, &cookie, "Home").await;
    let account = book_steps::account(
        &app,
        &cookie,
        &portfolio,
        json!({ "name": "Book", "kind": "book_entry", "tracks_cash": true }),
    )
    .await;
    let stock = book_steps::instrument(&app, "Nokia", InstrumentKind::Stock, "EUR").await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        book_steps::deposit(account, "2025-11-20", "1000"),
    )
    .await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        json!({
            "account_id": account, "instrument_id": stock, "kind": "buy",
            "date": "2025-12-01", "quantity": "10", "price": "10",
        }),
    )
    .await;
    add_prices(
        &app,
        stock,
        "EUR",
        &[("2025-12-01", "10"), ("2026-10-01", "20")],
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

fn evaluate(scope: Scope, expression: &str, context: &dyn Context) -> Result<Value, EvalError> {
    Formula::parse(scope, expression)
        .unwrap_or_else(|error| panic!("{expression}: {error}"))
        .evaluate(context)
}

fn number(value: Value) -> Decimal {
    match value {
        Value::Number(number) => number,
        other => panic!("expected a number, found {other:?}"),
    }
}

fn number_of(text: &str) -> Decimal {
    text.parse()
        .unwrap_or_else(|error| panic!("{text}: {error}"))
}

async fn stored(fixture: &Fixture) -> saffron_db::portfolios::Portfolio {
    saffron_db::portfolios::get(
        &fixture.app.state.pool,
        fixture.portfolio.as_i64().expect("portfolio id"),
    )
    .await
    .expect("query")
    .expect("the portfolio is stored")
}

#[tokio::test]
async fn the_portfolio_context_matches_the_views() {
    let fixture = fixture().await;
    let id = fixture.portfolio.as_i64().expect("portfolio id");
    let positions = fixture
        .app
        .get(&format!("/api/portfolios/{id}/positions"))
        .cookie(&fixture.cookie)
        .send()
        .await;
    assert_eq!(positions.status, StatusCode::OK, "{:?}", positions.json());
    let positions = positions.json();
    let performance = fixture
        .app
        .get(&format!(
            "/api/portfolios/{id}/performance?from=2025-11-25&to=2026-11-25"
        ))
        .cookie(&fixture.cookie)
        .send()
        .await;
    assert_eq!(
        performance.status,
        StatusCode::OK,
        "{:?}",
        performance.json()
    );
    let performance = performance.json();

    let contexts = contexts(&fixture.app.state, &stored(&fixture).await, true)
        .await
        .expect("contexts");
    let context = &contexts.portfolio;

    assert_eq!(
        number(evaluate(Scope::Portfolio, "portfolio.total_value", context).expect("total")),
        number_of(positions["total"].as_str().expect("the total is text"))
    );
    let holdings = fixture
        .app
        .get(&format!("/api/portfolios/{id}/holdings"))
        .cookie(&fixture.cookie)
        .send()
        .await;
    assert_eq!(holdings.status, StatusCode::OK, "{:?}", holdings.json());
    let cash: Decimal = holdings
        .json()
        .as_array()
        .expect("the holdings are a list")
        .iter()
        .map(|account| number_of(account["cash"].as_str().expect("the cash is text")))
        .sum();
    assert_eq!(
        number(evaluate(Scope::Portfolio, "portfolio.cash_value", context).expect("cash")),
        cash
    );
    assert_eq!(
        number(evaluate(Scope::Portfolio, "portfolio.invested_value", context).expect("invested")),
        Decimal::from(200)
    );
    assert_eq!(
        number(evaluate(Scope::Portfolio, "portfolio.holdings_count", context).expect("count")),
        Decimal::from(1)
    );
    assert_eq!(
        number(evaluate(Scope::Portfolio, "portfolio.twr_percent", context).expect("twr")),
        number_of(
            performance["twr_percent"]
                .as_str()
                .expect("the TWR is text")
        )
    );

    money_matches_views(context, &positions, &performance);

    holding_matches_positions(&contexts, &positions, fixture.stock);
}

/// The money, weight, and allocation values against the API views.
fn money_matches_views(
    context: &saffron_server::formulas::PortfolioValues,
    positions: &Json,
    performance: &Json,
) {
    for (expression, field) in [
        ("portfolio.day_change_value", "day_change_value"),
        ("portfolio.day_change_percent", "day_change_percent"),
    ] {
        assert_eq!(
            number(evaluate(Scope::Portfolio, expression, context).expect(expression)),
            number_of(positions[field].as_str().expect("the change is text")),
            "{expression}"
        );
    }
    let weight = number_of(
        positions["positions"][0]["weight_percent"]
            .as_str()
            .expect("the weight is text"),
    );
    for expression in ["portfolio.max_weight()", "portfolio.top_weight(1)"] {
        assert_eq!(
            number(evaluate(Scope::Portfolio, expression, context).expect(expression)),
            weight,
            "{expression}"
        );
    }
    let equity = performance["allocation"]["asset_class"]
        .as_array()
        .expect("the allocation is a list")
        .iter()
        .find(|share| share["key"] == "equity")
        .expect("an equity share");
    assert_eq!(
        number(
            evaluate(
                Scope::Portfolio,
                "portfolio.asset_class_weight(\"equity\")",
                context
            )
            .expect("the class weight")
        ),
        number_of(
            equity["weight_percent"]
                .as_str()
                .expect("the weight is text")
        )
    );
}

/// Every documented holding field against its position row.
fn holding_matches_positions(
    contexts: &saffron_server::formulas::Contexts,
    positions: &Json,
    instrument: i64,
) {
    let holding = contexts
        .holdings
        .iter()
        .find(|row| row.instrument_id == instrument)
        .expect("the priced holding");
    let position = positions["positions"]
        .as_array()
        .expect("positions are a list")
        .iter()
        .find(|position| position["instrument_id"].as_i64() == Some(instrument))
        .expect("the priced position");
    for (expression, field) in [
        ("holding.value_base", "value"),
        ("holding.weight_percent", "weight_percent"),
        ("holding.day_change_value_base", "day_change_value"),
        ("holding.cost_basis_account", "cost_basis"),
        ("holding.unrealised_account", "unrealised"),
    ] {
        assert_eq!(
            number(evaluate(Scope::Holding, expression, &holding.values).expect(expression)),
            number_of(position[field].as_str().expect("the field is text")),
            "{expression}"
        );
    }
    assert_eq!(
        number(evaluate(Scope::Holding, "holding.latest_price", &holding.values).expect("price")),
        number_of(
            position["latest_price"]["close"]
                .as_str()
                .expect("the price is text")
        )
    );
    for (expression, field) in [
        ("holding.account_currency", "account_currency"),
        ("holding.instrument_currency", "instrument_currency"),
    ] {
        assert_eq!(
            evaluate(Scope::Holding, expression, &holding.values).expect(expression),
            Value::Text(
                position[field]
                    .as_str()
                    .expect("the currency is text")
                    .to_owned()
            ),
            "{expression}"
        );
    }
}

#[tokio::test]
async fn an_unpriced_holding_is_unavailable_and_still_listed() {
    let fixture = fixture().await;
    let unpriced =
        book_steps::instrument(&fixture.app, "Unpriced", InstrumentKind::Stock, "EUR").await;
    book_steps::record(
        &fixture.app,
        &fixture.cookie,
        &fixture.portfolio,
        json!({
            "account_id": fixture.account, "instrument_id": unpriced, "kind": "buy",
            "date": "2026-01-06", "quantity": "5", "price": "10",
        }),
    )
    .await;

    let contexts = contexts(&fixture.app.state, &stored(&fixture).await, true)
        .await
        .expect("contexts");

    assert!(matches!(
        evaluate(
            Scope::Portfolio,
            "portfolio.total_value",
            &contexts.portfolio
        ),
        Err(EvalError::Unavailable { .. })
    ));
    assert_eq!(
        number(
            evaluate(
                Scope::Portfolio,
                "portfolio.holdings_count",
                &contexts.portfolio
            )
            .expect("count")
        ),
        Decimal::from(2)
    );

    let unpriced_values = &contexts
        .holdings
        .iter()
        .find(|row| row.instrument_id == unpriced)
        .expect("the unpriced holding is listed")
        .values;
    assert_eq!(
        number(evaluate(Scope::Holding, "holding.quantity", unpriced_values).expect("quantity")),
        Decimal::from(5)
    );
    assert!(matches!(
        evaluate(Scope::Holding, "holding.value_base", unpriced_values),
        Err(EvalError::Unavailable { .. })
    ));
    assert_eq!(
        contexts.holdings.len(),
        2,
        "the priced and unpriced holdings are both listed"
    );
}

#[tokio::test]
async fn a_future_dated_buy_is_not_a_holding() {
    let fixture = fixture().await;
    let future = book_steps::instrument(&fixture.app, "Future", InstrumentKind::Stock, "EUR").await;
    book_steps::record(
        &fixture.app,
        &fixture.cookie,
        &fixture.portfolio,
        json!({
            "account_id": fixture.account, "instrument_id": future, "kind": "buy",
            "date": "2026-12-01", "quantity": "5", "price": "10",
        }),
    )
    .await;

    let contexts = contexts(&fixture.app.state, &stored(&fixture).await, true)
        .await
        .expect("contexts");

    assert_eq!(
        contexts.holdings.len(),
        1,
        "a transaction dated after today is not a holding yet"
    );
    assert_eq!(
        number(
            evaluate(
                Scope::Portfolio,
                "portfolio.holdings_count",
                &contexts.portfolio
            )
            .expect("count")
        ),
        Decimal::from(1)
    );
    assert_eq!(
        number(
            evaluate(
                Scope::Portfolio,
                "portfolio.total_value",
                &contexts.portfolio
            )
            .expect("total")
        ),
        Decimal::from(1100)
    );
}

#[tokio::test]
async fn a_missing_rate_hides_the_total_but_not_the_cash() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let portfolio = portfolio(&app, &cookie, "Home").await;
    let account = book_steps::account(
        &app,
        &cookie,
        &portfolio,
        json!({ "name": "Book", "kind": "book_entry", "tracks_cash": true }),
    )
    .await;
    let stock = book_steps::instrument(&app, "Nokia", InstrumentKind::Stock, "USD").await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        book_steps::deposit(account, "2026-01-02", "1000"),
    )
    .await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        json!({
            "account_id": account, "instrument_id": stock, "kind": "buy",
            "date": "2026-01-05", "quantity": "10", "price": "50",
        }),
    )
    .await;
    add_prices(&app, stock, "USD", &[("2026-01-05", "50")]).await;

    let contexts = contexts(
        &app.state,
        &saffron_db::portfolios::get(&app.state.pool, portfolio.as_i64().expect("id"))
            .await
            .expect("query")
            .expect("the portfolio is stored"),
        false,
    )
    .await
    .expect("contexts");

    assert!(matches!(
        evaluate(
            Scope::Portfolio,
            "portfolio.total_value",
            &contexts.portfolio
        ),
        Err(EvalError::Unavailable { .. })
    ));
    assert_eq!(
        number(
            evaluate(
                Scope::Portfolio,
                "portfolio.cash_value",
                &contexts.portfolio
            )
            .expect("cash")
        ),
        Decimal::from(500)
    );
    assert_eq!(
        number(
            evaluate(
                Scope::Portfolio,
                "portfolio.holdings_count",
                &contexts.portfolio
            )
            .expect("count")
        ),
        Decimal::from(1),
        "the book still counts the holding whose rate is missing"
    );
    assert_eq!(contexts.holdings.len(), 1);
    let holding = &contexts.holdings[0].values;
    assert_eq!(
        number(evaluate(Scope::Holding, "holding.latest_price", holding).expect("price")),
        Decimal::from(50),
        "the price is in the instrument's currency and needs no rate"
    );
    assert!(matches!(
        evaluate(Scope::Holding, "holding.value_base", holding),
        Err(EvalError::Unavailable { .. })
    ));
}
