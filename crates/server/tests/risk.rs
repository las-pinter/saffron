//! The risk figures over HTTP: hand-computed weights and colours, a threshold
//! change that turns a colour, thresholds kept per portfolio, and a refusal for
//! every bad line.

mod common;

use axum::http::{Method, StatusCode};
use common::{
    Reply,
    book_steps::{self, deposit},
    instrument_steps::{Market, market},
    market_steps::add_prices,
    portfolio_steps::{Household, household, portfolio, share},
};
use saffron_core::instrument::InstrumentKind;
use saffron_db::{
    breakdown::{self, Dimension, Source, Weight},
    instruments::{self, NewInstrument, NewListing},
};
use serde_json::{Value, json};

/// An instrument with one listing; its region derives from its symbol.
async fn held(market: &Market, kind: InstrumentKind, name: &str, symbol: &str) -> i64 {
    let new = NewInstrument {
        kind,
        name,
        isin: None,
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

/// `GET /api/portfolios/{id}/risk`.
async fn risk(market: &Market, portfolio: &Value) -> Value {
    let reply = market
        .app
        .get(&format!(
            "/api/portfolios/{}/risk",
            portfolio.as_i64().expect("portfolio id")
        ))
        .cookie(&market.admin)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());
    reply.json()
}

/// `PUT /api/portfolios/{id}/risk/thresholds/{figure}` as the administrator.
async fn set_line(market: &Market, portfolio: &Value, figure: &str, body: Value) -> Reply {
    market
        .app
        .call(
            Method::PUT,
            &format!(
                "/api/portfolios/{}/risk/thresholds/{figure}",
                portfolio.as_i64().expect("portfolio id")
            ),
        )
        .cookie(&market.admin)
        .json(body)
        .send()
        .await
}

/// The figure named `key` in a risk answer.
fn figure<'a>(view: &'a Value, key: &str) -> &'a Value {
    view["figures"]
        .as_array()
        .expect("the figures")
        .iter()
        .find(|figure| figure["key"] == key)
        .unwrap_or_else(|| panic!("no {key} figure in {view}"))
}

/// The fund's hand-entered breakdown: 60/40 regions, all technology, USD, and
/// a tenth of it in Apple.
async fn enter_fund_breakdown(market: &Market, fund: i64) {
    let weight = |dimension, key: &str, percent: &str| Weight {
        dimension,
        key: key.to_owned(),
        weight: percent.parse().expect("decimal"),
        source: Source::Hand,
        as_of: None,
    };
    let weights = [
        weight(Dimension::Region, "north_america", "60"),
        weight(Dimension::Region, "europe", "40"),
        weight(Dimension::Sector, "technology", "100"),
        weight(Dimension::Currency, "USD", "100"),
        weight(Dimension::Holding, "Apple Inc.", "10"),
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

/// A portfolio worth 2000: a stock at half of it, a broken-down fund at a
/// quarter, a bare fund at a little under a quarter, and a little cash.
async fn weighted() -> (Market, Value) {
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

    let stock = held(&market, InstrumentKind::Stock, "Nokia", "NOKIA.HE").await;
    let fund = held(&market, InstrumentKind::Fund, "OP-World", "0P0000ABC.F").await;
    let bare = held(&market, InstrumentKind::Fund, "Bare Fund", "0P0000ABD.F").await;
    for (instrument, close) in [(stock, "10"), (fund, "50"), (bare, "100")] {
        add_prices(
            &market.app,
            instrument,
            "EUR",
            &[("2026-11-19", close), ("2026-11-24", close)],
        )
        .await;
    }
    buy(&market, &portfolio, account, stock, "100", "10").await;
    buy(&market, &portfolio, account, fund, "10", "50").await;
    buy(&market, &portfolio, account, bare, "4.9", "100").await;
    enter_fund_breakdown(&market, fund).await;

    (market, portfolio)
}

#[tokio::test]
async fn every_figure_matches_a_hand_computed_weight() {
    let (market, portfolio) = weighted().await;
    // The equity target is 90%, so the book sits 9.5 points above it.
    let reply = market
        .app
        .call(
            Method::PUT,
            &format!(
                "/api/portfolios/{}/targets",
                portfolio.as_i64().expect("portfolio id")
            ),
        )
        .cookie(&market.admin)
        .json(json!({ "asset_class": { "equity": "90" }, "region": {} }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());

    let view = risk(&market, &portfolio).await;

    assert_eq!(view["as_of"], "2026-11-25", "{view}");
    assert_eq!(view["base_currency"], "EUR");
    // The stock is half the book, so the largest holding is 50% and reads red.
    let holding = figure(&view, "largest_holding");
    assert_eq!(holding["value"], "50");
    assert_eq!(holding["unit"], "percent");
    assert_eq!(holding["level"], "red");
    assert_eq!(holding["amber"], "20");
    assert_eq!(holding["red"], "30");
    assert_eq!(holding["custom"], false);
    // Europe holds the stock's half, the fund's 40% of a quarter, and the bare
    // fund's 24.5%: 84.5%, so amber.
    let region = figure(&view, "largest_region");
    assert_eq!(region["value"], "84.5");
    assert_eq!(region["level"], "amber");
    // Technology is only the broken-down fund's quarter, below the 30% line.
    let sector = figure(&view, "largest_sector");
    assert_eq!(sector["value"], "25");
    assert_eq!(sector["level"], "green");
    // EUR is the stock's 50% and the cash's 0.5%, so 49.5% sits outside it.
    let outside = figure(&view, "outside_base_currency");
    assert_eq!(outside["value"], "49.5");
    assert_eq!(outside["level"], "green");
    // Equity is 99.5% against a 90% target: 9.5 points above it, so amber.
    let equity = figure(&view, "equity_above_target");
    assert_eq!(equity["value"], "9.5");
    assert_eq!(equity["unit"], "percentage_points");
    assert_eq!(equity["level"], "amber");
    // The value never moved, so neither the volatility nor the fall from a peak
    // has anything to show.
    assert_eq!(figure(&view, "volatility")["value"], "0");
    assert_eq!(figure(&view, "volatility")["level"], "green");
    assert_eq!(figure(&view, "drawdown")["value"], "0");
    assert_eq!(figure(&view, "drawdown")["level"], "green");
    // Every figure is listed, in display order.
    let keys: Vec<&str> = view["figures"]
        .as_array()
        .expect("the figures")
        .iter()
        .map(|figure| figure["key"].as_str().expect("a key"))
        .collect();
    assert_eq!(
        keys,
        [
            "largest_holding",
            "largest_region",
            "largest_sector",
            "outside_base_currency",
            "equity_above_target",
            "volatility",
            "drawdown"
        ]
    );
}

#[tokio::test]
async fn a_changed_threshold_changes_the_colour() {
    let (market, portfolio) = weighted().await;
    assert_eq!(
        figure(&risk(&market, &portfolio).await, "largest_holding")["level"],
        "red"
    );

    let reply = set_line(
        &market,
        &portfolio,
        "largest_holding",
        json!({ "amber": "60", "red": "70" }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());
    let holding = figure(&reply.json(), "largest_holding").clone();
    assert_eq!(holding["level"], "green");
    assert_eq!(holding["amber"], "60");
    assert_eq!(holding["red"], "70");
    assert_eq!(holding["custom"], true);
    // The change is stored, not only answered.
    let stored = figure(&risk(&market, &portfolio).await, "largest_holding").clone();
    assert_eq!(stored["amber"], "60");
    assert_eq!(stored["custom"], true);
    // And the audit names the figure and its new lines.
    let detail: String = sqlx::query_scalar(
        "SELECT detail FROM audit_log WHERE action = 'portfolio.risk_threshold'",
    )
    .fetch_one(&market.app.state.pool)
    .await
    .expect("the audit row");
    assert!(
        detail.contains("\"figure\":\"largest_holding\""),
        "{detail}"
    );
    assert!(detail.contains("\"amber\":\"60\""), "{detail}");
}

#[tokio::test]
async fn a_threshold_is_kept_per_portfolio() {
    let (market, first) = weighted().await;
    let other = portfolio(&market.app, &market.admin, "Other").await;
    let reply = set_line(
        &market,
        &first,
        "largest_sector",
        json!({ "amber": "10", "red": "20" }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());

    // The other portfolio keeps the default lines, and reads its empty book
    // green rather than red.
    let view = risk(&market, &other).await;
    let sector = figure(&view, "largest_sector");
    assert_eq!(sector["amber"], "30");
    assert_eq!(sector["custom"], false);
    assert_eq!(sector["value"], Value::Null, "{view}");
    assert_eq!(sector["level"], "green");
    // A changed line is a change to one figure only.
    let changed = risk(&market, &first).await;
    assert_eq!(figure(&changed, "largest_sector")["amber"], "10");
    assert_eq!(figure(&changed, "largest_holding")["amber"], "20");
}

#[tokio::test]
async fn a_bad_line_is_refused() {
    let (market, portfolio) = weighted().await;

    // An unknown figure is not a route.
    let reply = market
        .app
        .call(
            Method::PUT,
            &format!(
                "/api/portfolios/{}/risk/thresholds/largest_nothing",
                portfolio.as_i64().expect("portfolio id")
            ),
        )
        .cookie(&market.admin)
        .json(json!({ "amber": "1", "red": "2" }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.json());
    // The red line must sit above the amber one.
    let reply = set_line(
        &market,
        &portfolio,
        "volatility",
        json!({ "amber": "25", "red": "25" }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.json());
    assert_eq!(reply.json()["error"], "thresholds_out_of_order");
    // A line is decimal text, never negative.
    let reply = set_line(
        &market,
        &portfolio,
        "volatility",
        json!({ "amber": "x", "red": "25" }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.json());
    let reply = set_line(
        &market,
        &portfolio,
        "volatility",
        json!({ "amber": "-1", "red": "25" }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.json());
    assert_eq!(reply.json()["error"], "invalid_threshold");
    // A field that is not one of the two is refused, not ignored.
    let reply = set_line(
        &market,
        &portfolio,
        "volatility",
        json!({ "amber": "1", "red": "2", "green": "0" }),
    )
    .await;
    assert_eq!(
        reply.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        reply.json()
    );
    // Nothing was stored by any of the refusals.
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM portfolio_risk_thresholds")
        .fetch_one(&market.app.state.pool)
        .await
        .expect("count");
    assert_eq!(stored, 0);
}

#[tokio::test]
async fn the_series_figures_read_the_daily_value() {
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
        deposit(account, "2026-11-19", "1000"),
    )
    .await;
    let stock = held(&market, InstrumentKind::Stock, "Nokia", "NOKIA.HE").await;
    buy(&market, &portfolio, account, stock, "10", "10").await;
    // Ten units and 900 of cash: 1000, 1000, 980, 980, 990, 990, 960.
    add_prices(
        &market.app,
        stock,
        "EUR",
        &[
            ("2026-11-19", "10"),
            ("2026-11-20", "10"),
            ("2026-11-21", "8"),
            ("2026-11-22", "8"),
            ("2026-11-23", "9"),
            ("2026-11-24", "9"),
            ("2026-11-25", "6"),
        ],
    )
    .await;

    let view = risk(&market, &portfolio).await;

    // The peak is 1000 and the trough 960: a 4% fall from the peak.
    assert_eq!(figure(&view, "drawdown")["value"], "4", "{view}");
    // Six calendar-day returns (0, -2%, 0, +100/980, 0, -30/990) have a sample
    // standard deviation of 0.0151948, annualised over 365 days: 29.0296%, which
    // sits above the 25% red line.
    let volatility = figure(&view, "volatility")["value"]
        .as_str()
        .expect("a written value")
        .parse::<f64>()
        .expect("a number");
    assert!(
        (29.02..29.03).contains(&volatility),
        "annualised volatility was {volatility}"
    );
    assert_eq!(figure(&view, "volatility")["level"], "red");
}

#[tokio::test]
async fn cash_and_an_unexplained_holding_read_no_region_or_sector() {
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
        deposit(account, "2026-11-19", "1000"),
    )
    .await;

    // The map puts cash in `global`, which is not one area, so neither the
    // region nor the sector figure reads a warning from a cash-only book.
    let view = risk(&market, &portfolio).await;
    assert_eq!(
        figure(&view, "largest_region")["value"],
        Value::Null,
        "{view}"
    );
    assert_eq!(figure(&view, "largest_region")["level"], "green");
    assert_eq!(figure(&view, "largest_sector")["value"], Value::Null);
    // The cash is in the base currency, so none of the book sits outside it.
    assert_eq!(figure(&view, "outside_base_currency")["value"], "0");
    assert_eq!(figure(&view, "largest_holding")["value"], Value::Null);
}

#[tokio::test]
async fn a_viewer_reads_the_figures_but_may_not_change_a_line() {
    let Household { app, admin, member } = household().await;
    let portfolio = portfolio(&app, &admin, "Home").await;
    share(&app, &admin, &portfolio, "member", "viewer").await;
    let path = format!("/api/portfolios/{portfolio}/risk");

    let read = app.get(&path).cookie(&member).send().await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.json());
    assert!(figure(&read.json(), "largest_holding")["level"].is_string());

    let write = app
        .call(Method::PUT, &format!("{path}/thresholds/largest_holding"))
        .cookie(&member)
        .json(json!({ "amber": "10", "red": "20" }))
        .send()
        .await;
    assert_eq!(write.status, StatusCode::FORBIDDEN, "{}", write.json());
}
