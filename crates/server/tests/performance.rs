//! Performance over HTTP: the value series, TWR and XIRR, the benchmark, the
//! allocation with its targets, and who may read or change them.

mod common;

use axum::http::{Method, StatusCode};
use common::{
    TestApp, book_steps,
    market_steps::{add_fx, add_prices},
    portfolio_steps::{household, portfolio, share},
};
use jiff::Timestamp;
use rust_decimal::Decimal;
use saffron_core::instrument::InstrumentKind;
use saffron_db::instruments::{self, NewInstrument, NewListing};
use serde_json::{Value, json};

const CLOCK_DAY: &str = "2026-11-25";

struct Fixture {
    app: TestApp,
    cookie: String,
    portfolio: Value,
    account: i64,
    stock: i64,
}

/// A portfolio with 1000 EUR deposited, 10 shares bought at 50 EUR, and prices at
/// 50, 55, and 60 EUR. Its TWR over 2026-01-02 to 2026-02-10 is 10 percent.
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
    add_prices(
        &app,
        stock,
        "EUR",
        &[
            ("2026-01-05", "50"),
            ("2026-01-20", "55"),
            ("2026-02-01", "60"),
        ],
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

async fn instrument_with_isin(
    app: &TestApp,
    symbol: &str,
    isin: &str,
    kind: InstrumentKind,
    currency: &str,
) -> i64 {
    let now = "2026-01-01T00:00:00Z"
        .parse::<Timestamp>()
        .expect("timestamp");
    instruments::create(
        &app.state.pool,
        NewInstrument {
            kind,
            name: symbol,
            isin: Some(isin),
            currency,
        },
        NewListing {
            provider: "test",
            symbol,
            exchange: None,
            currency,
            timezone: None,
        },
        now,
    )
    .await
    .expect("instrument")
}

async fn performance(f: &Fixture, query: &str) -> Value {
    let reply = f
        .app
        .get(&format!(
            "/api/portfolios/{}/performance{query}",
            f.portfolio
        ))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()
}

fn dec(value: &Value) -> Decimal {
    value
        .as_str()
        .expect("decimal text")
        .parse()
        .expect("a decimal")
}

fn near(value: &Value, expected: &str) -> bool {
    (dec(value) - expected.parse::<Decimal>().expect("expected")).abs()
        <= "0.01".parse::<Decimal>().expect("tolerance")
}

fn share_of<'a>(shares: &'a Value, key: &str) -> &'a Value {
    shares
        .as_array()
        .expect("shares are a list")
        .iter()
        .find(|share| share["key"] == json!(key))
        .expect("the share")
}

async fn set_benchmark(f: &Fixture, body: Value) -> common::Reply {
    f.app
        .call(
            Method::PUT,
            &format!("/api/portfolios/{}/benchmark", f.portfolio),
        )
        .cookie(&f.cookie)
        .json(body)
        .send()
        .await
}

async fn classify(f: &Fixture, instrument: i64, body: Value) -> common::Reply {
    f.app
        .call(
            Method::PUT,
            &format!("/api/instruments/{instrument}/classification"),
        )
        .cookie(&f.cookie)
        .json(body)
        .send()
        .await
}

async fn set_targets(f: &Fixture, body: Value) -> common::Reply {
    f.app
        .call(
            Method::PUT,
            &format!("/api/portfolios/{}/targets", f.portfolio),
        )
        .cookie(&f.cookie)
        .json(body)
        .send()
        .await
}

async fn set_stand_in(f: &Fixture, instrument: i64, body: Value) -> common::Reply {
    f.app
        .call(
            Method::PUT,
            &format!("/api/instruments/{instrument}/stand-in"),
        )
        .cookie(&f.cookie)
        .json(body)
        .send()
        .await
}

#[test]
fn classifications_have_sensible_defaults() {
    use saffron_server::performance::{default_asset_class, default_region};

    assert_eq!(default_asset_class(InstrumentKind::Stock), "equity");
    assert_eq!(default_asset_class(InstrumentKind::Bond), "bond");
    assert_eq!(default_asset_class(InstrumentKind::Crypto), "crypto");
    assert_eq!(default_region(Some("NOKIA.HE")), "europe");
    assert_eq!(default_region(Some("AAPL")), "north_america");
    assert_eq!(default_region(Some("7203.T")), "asia");
    assert_eq!(default_region(Some("X.ZZ")), "other");
    assert_eq!(default_region(None), "other");
}

#[tokio::test]
async fn reports_the_value_series_and_returns() {
    let f = fixture().await;

    let view = performance(&f, "?from=2026-01-02&to=2026-02-10").await;

    assert_eq!(view["from"], json!("2026-01-02"));
    assert_eq!(view["to"], json!("2026-02-10"));
    assert_eq!(view["base_currency"], json!("EUR"));
    let points = view["points"].as_array().expect("points");
    assert_eq!(points.len(), 40);
    assert_eq!(points[0]["value"], json!("1000"), "the deposit's day");
    assert_eq!(points[3]["value"], json!("1000"), "the buy's day");
    assert_eq!(points[18]["value"], json!("1050"));
    assert_eq!(points[39]["value"], json!("1100"));
    assert!(
        near(&view["twr_percent"], "10"),
        "{:?}",
        view["twr_percent"]
    );
    assert!(
        near(&view["xirr_percent"], "144.001827"),
        "{:?}",
        view["xirr_percent"]
    );
    assert_eq!(view["unpriced_instruments"], json!([]));
    assert_eq!(view["unpriced_currencies"], json!([]));

    // The last day rose from 1000 to 1050 when the price reached 55.
    let rising = performance(&f, "?from=2026-01-05&to=2026-01-20").await;
    assert_eq!(rising["day_change_value"], json!("50"));
    assert!(
        near(&rising["day_change_percent"], "5"),
        "{:?}",
        rising["day_change_percent"]
    );
    let single = performance(&f, "?from=2026-02-10&to=2026-02-10").await;
    assert_eq!(single["day_change_value"], json!(null));
    assert_eq!(single["day_change_percent"], json!(null));
}

#[tokio::test]
async fn a_deposit_is_not_a_gain() {
    let f = fixture().await;
    // 100 more euros on the last day of the range; the price does not move.
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        book_steps::deposit(f.account, "2026-02-10", "100"),
    )
    .await;

    let view = performance(&f, "?from=2026-02-09&to=2026-02-10").await;
    assert_eq!(view["day_change_value"], json!("0"));
    assert!(
        near(&view["day_change_percent"], "0"),
        "{:?}",
        view["day_change_percent"]
    );
}

#[tokio::test]
async fn a_transfer_in_is_not_a_gain() {
    let f = fixture().await;
    // 5 more shares arrive on the last day of the range at the day's close;
    // the day's move is its flow, not a gain.
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({
            "account_id": f.account, "instrument_id": f.stock, "kind": "transfer_in",
            "date": "2026-02-10", "quantity": "5", "price": "60",
        }),
    )
    .await;

    let view = performance(&f, "?from=2026-02-09&to=2026-02-10").await;
    assert_eq!(view["points"][1]["flow"], json!("300"));
    assert_eq!(view["day_change_value"], json!("0"));
    assert!(
        near(&view["day_change_percent"], "0"),
        "{:?}",
        view["day_change_percent"]
    );
}

#[tokio::test]
async fn a_transfer_out_is_not_a_loss() {
    let f = fixture().await;
    // 5 shares leave on the last day of the range at the day's close.
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({
            "account_id": f.account, "instrument_id": f.stock, "kind": "transfer_out",
            "date": "2026-02-10", "quantity": "5",
        }),
    )
    .await;

    let view = performance(&f, "?from=2026-02-09&to=2026-02-10").await;
    assert_eq!(view["points"][1]["flow"], json!("-300"));
    assert_eq!(view["day_change_value"], json!("0"));
    assert!(
        near(&view["day_change_percent"], "0"),
        "{:?}",
        view["day_change_percent"]
    );
}

#[tokio::test]
async fn the_default_benchmark_is_compared_and_can_be_replaced() {
    let f = fixture().await;
    let default = instrument_with_isin(
        &f.app,
        "IWDA.AS",
        "IE00B4L5Y983",
        InstrumentKind::Etf,
        "EUR",
    )
    .await;
    add_prices(
        &f.app,
        default,
        "EUR",
        &[("2026-01-05", "100"), ("2026-02-01", "110")],
    )
    .await;
    let other = book_steps::instrument(&f.app, "BENCH.HE", InstrumentKind::Etf, "EUR").await;
    add_prices(
        &f.app,
        other,
        "EUR",
        &[("2026-01-05", "200"), ("2026-02-01", "180")],
    )
    .await;

    let view = performance(&f, "?from=2026-01-05&to=2026-02-10").await;
    assert_eq!(view["benchmark"]["instrument_id"], json!(default));
    assert!(near(&view["benchmark_percent"], "10"));

    let chosen = set_benchmark(&f, json!({ "instrument_id": other })).await;
    assert_eq!(chosen.status, StatusCode::OK, "{:?}", chosen.json());
    assert_eq!(chosen.json()["benchmark_instrument_id"], json!(other));

    let view = performance(&f, "?from=2026-01-05&to=2026-02-10").await;
    assert_eq!(view["benchmark"]["instrument_id"], json!(other));
    assert!(near(&view["benchmark_percent"], "-10"));

    let cleared = set_benchmark(&f, json!({ "instrument_id": null })).await;
    assert_eq!(cleared.status, StatusCode::OK);
    assert_eq!(cleared.json()["benchmark_instrument_id"], json!(null));
    let view = performance(&f, "?from=2026-01-05&to=2026-02-10").await;
    assert_eq!(view["benchmark"]["instrument_id"], json!(default));

    let unknown = set_benchmark(&f, json!({ "instrument_id": 999_999 })).await;
    assert_eq!(unknown.status, StatusCode::BAD_REQUEST);
    assert_eq!(unknown.json()["error"], json!("unknown_instrument"));
}

#[tokio::test]
async fn classification_is_stored_and_drives_the_allocation() {
    let f = fixture().await;

    let shown = f
        .app
        .get(&format!("/api/instruments/{}", f.stock))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(shown.status, StatusCode::OK);
    assert_eq!(shown.json()["asset_class"], json!("equity"));
    assert_eq!(shown.json()["region"], json!("north_america"));

    let reply = classify(
        &f,
        f.stock,
        json!({ "asset_class": "Bond", "region": " Europe " }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(reply.json()["asset_class"], json!("bond"));
    assert_eq!(reply.json()["region"], json!("europe"));

    let view = performance(&f, "?from=2026-01-02&to=2026-02-10").await;
    assert_eq!(
        share_of(&view["allocation"]["asset_class"], "bond")["value"],
        json!("600")
    );
    assert_eq!(
        share_of(&view["allocation"]["region"], "europe")["value"],
        json!("600")
    );
    assert!(
        view["allocation"]["asset_class"]
            .as_array()
            .expect("shares")
            .iter()
            .all(|share| share["key"] != json!("equity"))
    );

    let reply = classify(
        &f,
        f.stock,
        json!({ "asset_class": "equity", "region": "europe" }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json()["asset_class"], json!("equity"));

    for body in [
        json!({ "asset_class": "gold", "region": "europe" }),
        json!({ "asset_class": "equity", "region": "moon" }),
    ] {
        let refused = classify(&f, f.stock, body).await;
        assert_eq!(
            refused.status,
            StatusCode::BAD_REQUEST,
            "{:?}",
            refused.json()
        );
        assert_eq!(refused.json()["error"], json!("invalid_classification"));
    }
    let missing = classify(
        &f,
        999_999,
        json!({ "asset_class": "equity", "region": "europe" }),
    )
    .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_stand_in_defaults_by_class_and_region_and_can_be_chosen() {
    let f = fixture().await;
    // The fixture's stock is listed as "Nokia", which has no exchange suffix,
    // so it defaults to north_america.
    let shown = f
        .app
        .get(&format!("/api/instruments/{}", f.stock))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(
        shown.json()["stand_in"],
        json!({ "symbol": "^GSPC", "chosen": false })
    );

    // Classifying it gives the region its own index.
    let classified = classify(
        &f,
        f.stock,
        json!({ "asset_class": "equity", "region": "europe" }),
    )
    .await;
    assert_eq!(classified.status, StatusCode::OK);
    assert_eq!(
        classified.json()["stand_in"],
        json!({ "symbol": "^STOXX50E", "chosen": false })
    );

    let chosen = set_stand_in(&f, f.stock, json!({ "symbol": " EEM " })).await;
    assert_eq!(chosen.status, StatusCode::OK, "{:?}", chosen.json());
    assert_eq!(
        chosen.json()["stand_in"],
        json!({ "symbol": "EEM", "chosen": true })
    );

    let cleared = set_stand_in(&f, f.stock, json!({ "symbol": null })).await;
    assert_eq!(cleared.status, StatusCode::OK);
    assert_eq!(
        cleared.json()["stand_in"],
        json!({ "symbol": "^STOXX50E", "chosen": false })
    );

    let refused = set_stand_in(&f, f.stock, json!({ "symbol": "two words" })).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    assert_eq!(refused.json()["error"], json!("invalid_symbol"));

    for symbol in ["../x", "a/b"] {
        let refused = set_stand_in(&f, f.stock, json!({ "symbol": symbol })).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{symbol}");
    }

    // A body without the field cannot clear the choice by accident.
    let omitted = set_stand_in(&f, f.stock, json!({})).await;
    assert_eq!(
        omitted.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{:?}",
        omitted.json()
    );

    let missing = set_stand_in(&f, 999_999, json!({ "symbol": "EEM" })).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);

    // The choose and the clear are audited; a refusal is not.
    let audited: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT action, target, detail FROM audit_log WHERE action = 'instrument.stand_in' ORDER BY id",
    )
    .fetch_all(&f.app.state.pool)
    .await
    .expect("the stand-in audits");
    assert_eq!(audited.len(), 2);
    assert_eq!(audited[0].1, "Nokia");
    assert_eq!(audited[0].2.as_deref(), Some("{\"symbol\":\"EEM\"}"));
    assert_eq!(audited[1].2.as_deref(), Some("{\"symbol\":null}"));
}

#[tokio::test]
async fn targets_are_validated_and_show_drift() {
    let f = fixture().await;

    let stored = set_targets(
        &f,
        json!({ "asset_class": { "equity": "60", "cash": "40" } }),
    )
    .await;
    assert_eq!(stored.status, StatusCode::OK, "{:?}", stored.json());
    assert_eq!(
        stored.json(),
        json!({ "asset_class": { "cash": "40", "equity": "60" }, "region": {} })
    );

    let view = performance(&f, "?from=2026-01-02&to=2026-02-10").await;
    let equity = share_of(&view["allocation"]["asset_class"], "equity");
    assert_eq!(equity["target_percent"], json!("60"));
    assert!(near(&equity["value"], "600"));
    let weight = dec(&equity["weight_percent"]);
    let target: Decimal = "60".parse().expect("target");
    let drift = dec(&equity["drift_pp"]);
    assert!(
        (drift - (weight - target)).abs() <= "0.0001".parse::<Decimal>().expect("tolerance"),
        "drift {drift} against weight {weight}"
    );
    let cash = share_of(&view["allocation"]["asset_class"], "cash");
    assert_eq!(cash["target_percent"], json!("40"));

    for (body, code) in [
        (
            json!({ "asset_class": { "gold": "10" } }),
            json!("invalid_key"),
        ),
        (
            json!({ "asset_class": { "equity": "101" } }),
            json!("invalid_weight"),
        ),
        (
            json!({ "asset_class": { "equity": "-1" } }),
            json!("invalid_weight"),
        ),
        (
            json!({ "asset_class": { "equity": "60", "cash": "60" } }),
            json!("weights_over_100"),
        ),
    ] {
        let refused = set_targets(&f, body).await;
        assert_eq!(
            refused.status,
            StatusCode::BAD_REQUEST,
            "{:?}",
            refused.json()
        );
        assert_eq!(refused.json()["error"], code);
    }

    let unchanged = f
        .app
        .get(&format!("/api/portfolios/{}/targets", f.portfolio))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(unchanged.json()["asset_class"]["equity"], json!("60"));
}

#[tokio::test]
async fn a_holding_without_a_price_is_named_not_counted() {
    let f = fixture().await;
    let unpriced = book_steps::instrument(&f.app, "Silent", InstrumentKind::Stock, "EUR").await;
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({
            "account_id": f.account, "instrument_id": unpriced, "kind": "buy",
            "date": "2026-01-06", "quantity": "5", "price": "10",
        }),
    )
    .await;

    let view = performance(&f, "?from=2026-02-10&to=2026-02-10").await;

    // The cash is 1000 - 500 - 50 = 450; the priced holding is 600 and the unpriced
    // one counts as zero.
    assert_eq!(view["points"][0]["value"], json!("1050"));
    assert_eq!(view["unpriced_instruments"], json!([unpriced]));
}

#[tokio::test]
async fn a_usd_account_is_valued_at_the_ecb_rate() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let portfolio = portfolio(&app, &cookie, "Home").await;
    let account = book_steps::account(
        &app,
        &cookie,
        &portfolio,
        json!({ "name": "Dollars", "kind": "book_entry", "currency": "USD", "tracks_cash": true }),
    )
    .await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        book_steps::deposit(account, "2026-01-02", "500"),
    )
    .await;
    add_fx(&app, "USD", &[("2026-01-02", "1.10")]).await;
    let f = Fixture {
        app,
        cookie,
        portfolio,
        account,
        stock: 0,
    };

    let view = performance(&f, "?from=2026-01-02&to=2026-01-02").await;

    let expected: Decimal =
        "500".parse::<Decimal>().expect("amount") / "1.10".parse::<Decimal>().expect("rate");
    assert_eq!(view["points"][0]["value"], json!(expected.to_string()));
    assert_eq!(view["points"][0]["flow"], json!(expected.to_string()));
}

#[tokio::test]
async fn ranges_are_validated_and_access_is_enforced() {
    let h = household().await;
    let id = portfolio(&h.app, &h.admin, "Home").await;
    let base = format!("/api/portfolios/{id}");

    let empty = h
        .app
        .get(&format!("{base}/performance"))
        .cookie(&h.admin)
        .send()
        .await;
    assert_eq!(empty.status, StatusCode::OK, "{:?}", empty.json());
    assert_eq!(empty.json()["from"], json!(CLOCK_DAY));
    assert_eq!(empty.json()["to"], json!(CLOCK_DAY));
    assert_eq!(empty.json()["points"].as_array().expect("points").len(), 1);
    assert_eq!(empty.json()["twr_percent"], json!(null));
    assert_eq!(empty.json()["xirr_percent"], json!(null));

    for (query, code) in [
        ("?from=2026-02-01&to=2026-01-01", "invalid_range"),
        ("?from=yesterday", "invalid_date"),
        ("?from=2000-01-01&to=2026-11-25", "range_too_long"),
    ] {
        let refused = h
            .app
            .get(&format!("{base}/performance{query}"))
            .cookie(&h.admin)
            .send()
            .await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST);
        assert_eq!(refused.json()["error"], json!(code));
    }

    let stranger = h
        .app
        .get(&format!("{base}/performance"))
        .cookie(&h.member)
        .send()
        .await;
    assert_eq!(stranger.status, StatusCode::NOT_FOUND);

    share(&h.app, &h.admin, &id, "member", "viewer").await;
    let viewer = h
        .app
        .get(&format!("{base}/performance"))
        .cookie(&h.member)
        .send()
        .await;
    assert_eq!(viewer.status, StatusCode::OK);
    for (method, path, body) in [
        (Method::PUT, format!("{base}/targets"), json!({})),
        (Method::PUT, format!("{base}/benchmark"), json!({})),
    ] {
        let refused = h
            .app
            .call(method, &path)
            .cookie(&h.member)
            .json(body)
            .send()
            .await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{path}");
    }

    share(&h.app, &h.admin, &id, "member", "editor").await;
    for (path, body) in [
        (
            format!("{base}/targets"),
            json!({ "asset_class": { "equity": "100" } }),
        ),
        (
            format!("{base}/benchmark"),
            json!({ "instrument_id": null }),
        ),
    ] {
        let allowed = h
            .app
            .call(Method::PUT, &path)
            .cookie(&h.member)
            .json(body)
            .send()
            .await;
        assert_eq!(
            allowed.status,
            StatusCode::OK,
            "{path}: {:?}",
            allowed.json()
        );
    }
}

#[tokio::test]
async fn a_future_transaction_does_not_break_the_default_range() {
    let h = household().await;
    let future = portfolio(&h.app, &h.admin, "Future").await;
    let account = book_steps::account(
        &h.app,
        &h.admin,
        &future,
        json!({ "name": "Book", "kind": "book_entry", "tracks_cash": true }),
    )
    .await;
    book_steps::record(
        &h.app,
        &h.admin,
        &future,
        book_steps::deposit(account, "2026-12-01", "100"),
    )
    .await;

    let ahead = h
        .app
        .get(&format!("/api/portfolios/{future}/performance"))
        .cookie(&h.admin)
        .send()
        .await;

    assert_eq!(ahead.status, StatusCode::OK, "{:?}", ahead.json());
    assert_eq!(ahead.json()["from"], json!(CLOCK_DAY));
    assert_eq!(ahead.json()["to"], json!(CLOCK_DAY));
}
