//! The read-only grounding tools: their schemas, their answers, and the access
//! rule they share with the routes.

mod common;

use common::{TestApp, book_steps, portfolio_steps::portfolio};
use jiff::Timestamp;
use saffron_core::instrument::InstrumentKind;
use saffron_db::instruments::{self, NewInstrument, NewListing};
use saffron_server::tools;
use serde_json::{Value, json};

struct Fixture {
    app: TestApp,
    cookie: String,
    owner: i64,
    portfolio: i64,
    nokia: i64,
}

async fn fixture() -> Fixture {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let owner: i64 = sqlx::query_scalar("SELECT id FROM users ORDER BY id LIMIT 1")
        .fetch_one(&app.state.pool)
        .await
        .expect("the setup user");
    let id = portfolio(&app, &cookie, "Home").await;
    let portfolio = id.as_i64().expect("portfolio id");
    let account = book_steps::account(
        &app,
        &cookie,
        &id,
        json!({ "name": "Book", "kind": "book_entry", "currency": "EUR" }),
    )
    .await;
    let nokia = instruments::create(
        &app.state.pool,
        NewInstrument {
            kind: InstrumentKind::Stock,
            name: "Nokia",
            isin: None,
            currency: "EUR",
        },
        NewListing {
            provider: "yahoo",
            symbol: "NOKIA.HE",
            exchange: Some("Helsinki"),
            currency: "EUR",
            timezone: Some("Europe/Helsinki"),
        },
        "2026-11-20T09:00:00Z".parse::<Timestamp>().expect("time"),
    )
    .await
    .expect("the instrument");
    book_steps::record(
        &app,
        &cookie,
        &id,
        book_steps::deposit(account, "2026-11-20", "500"),
    )
    .await;
    book_steps::record(
        &app,
        &cookie,
        &id,
        json!({
            "account_id": account, "instrument_id": nokia, "kind": "buy",
            "date": "2026-11-20", "quantity": "10", "price": "50",
        }),
    )
    .await;
    Fixture {
        app,
        cookie,
        owner,
        portfolio,
        nokia,
    }
}

fn input(f: &Fixture, name: &str) -> Value {
    match name {
        "prices" => json!({ "instrument_id": f.nokia }),
        "lots" => json!({ "portfolio_id": f.portfolio, "instrument_id": f.nokia }),
        "performance" => json!({
            "portfolio_id": f.portfolio, "from": "2026-11-01", "to": "2026-11-25",
        }),
        _ => json!({ "portfolio_id": f.portfolio }),
    }
}

/// The subsystem each tool must name as its source.
fn source_of(name: &str) -> &'static str {
    match name {
        "portfolio_summary" => "saffron-book-and-prices",
        "holdings" | "lots" => "saffron-book",
        "performance" => "saffron-performance",
        "prices" => "saffron-price-store",
        "news" => "saffron-news",
        other => panic!("no expected source for {other}"),
    }
}

#[tokio::test]
async fn every_tool_answers_with_a_stamp_and_a_source() {
    let f = fixture().await;

    for name in tools::names() {
        let answer = tools::call(
            &f.app.state,
            f.owner,
            name,
            &input(&f, name),
            tools::Scope::Read,
        )
        .await
        .unwrap_or_else(|error| panic!("{name}: {error}"));

        assert!(
            answer.as_of.parse::<Timestamp>().is_ok(),
            "{name}: {}",
            answer.as_of
        );
        assert_eq!(answer.source, source_of(name), "{name}");
        assert!(!answer.data.is_null(), "{name}: {}", answer.data);
        if name == "portfolio_summary" {
            assert!(
                answer.data["valuation_day"].is_string(),
                "{name}: {}",
                answer.data
            );
        }
    }
}

#[tokio::test]
async fn the_schemas_match_their_snapshot() {
    let expected: Value =
        serde_json::from_str(include_str!("snapshots/tools.json")).expect("the snapshot is JSON");

    assert_eq!(tools::schemas(), expected);
}

#[tokio::test]
async fn the_schema_names_match_the_registry() {
    let schemas = tools::schemas();
    let names: Vec<&str> = schemas
        .as_array()
        .expect("the schemas are an array")
        .iter()
        .map(|schema| schema["name"].as_str().expect("a schema name"))
        .collect();

    assert_eq!(names, tools::names());
}

#[tokio::test]
async fn the_lots_tool_lists_the_bought_units() {
    let f = fixture().await;

    let answer = tools::call(
        &f.app.state,
        f.owner,
        "lots",
        &input(&f, "lots"),
        tools::Scope::Read,
    )
    .await
    .expect("the lots");

    let account = &answer.data["accounts"][0];
    assert_eq!(account["quantity"], json!("10"));
    assert_eq!(account["lots"].as_array().expect("lots").len(), 1);
}

#[tokio::test]
async fn another_user_gets_not_found() {
    let f = fixture().await;
    f.app.create_user(&f.cookie, "member").await;
    let member: i64 = sqlx::query_scalar("SELECT id FROM users WHERE username = 'member'")
        .fetch_one(&f.app.state.pool)
        .await
        .expect("the member");

    let mut refused = 0;
    for name in tools::names() {
        // Instruments are global market data, so `prices` has no portfolio to
        // check; another user reads it fine (see the test below).
        if name == "prices" {
            continue;
        }
        let error = tools::call(
            &f.app.state,
            member,
            name,
            &input(&f, name),
            tools::Scope::Read,
        )
        .await
        .expect_err("the refusal");
        assert_eq!(
            error.status(),
            axum::http::StatusCode::NOT_FOUND,
            "{name}: {error}"
        );
        refused += 1;
    }

    assert_eq!(refused, tools::names().len() - 1);
}

#[tokio::test]
async fn another_user_reads_the_prices() {
    let f = fixture().await;
    f.app.create_user(&f.cookie, "member").await;
    let member: i64 = sqlx::query_scalar("SELECT id FROM users WHERE username = 'member'")
        .fetch_one(&f.app.state.pool)
        .await
        .expect("the member");

    let answer = tools::call(
        &f.app.state,
        member,
        "prices",
        &input(&f, "prices"),
        tools::Scope::Read,
    )
    .await
    .expect("the prices");

    assert_eq!(answer.source, "saffron-price-store");
    assert_eq!(answer.data["instrument_id"], json!(f.nokia));
}

#[tokio::test]
async fn a_malformed_input_is_refused() {
    let f = fixture().await;

    let cases = [
        ("portfolio_summary", json!({})),
        ("portfolio_summary", json!({ "portfolio_id": "1" })),
        ("portfolio_summary", json!([])),
        (
            "performance",
            json!({ "portfolio_id": f.portfolio, "from": 5, "to": "2026-11-25" }),
        ),
        (
            "performance",
            json!({ "portfolio_id": f.portfolio, "from": "2026-11-01" }),
        ),
        (
            "news",
            json!({ "portfolio_id": f.portfolio, "limit": "ten" }),
        ),
        ("news", json!({ "portfolio_id": f.portfolio, "page": 2 })),
    ];

    for (name, input) in cases {
        let error = tools::call(&f.app.state, f.owner, name, &input, tools::Scope::Read)
            .await
            .expect_err("the refusal");
        assert_eq!(error.code(), "invalid_tool_input", "{name}: {input}");
    }
}

#[tokio::test]
async fn an_unknown_tool_is_refused() {
    let f = fixture().await;

    let refused = tools::call(
        &f.app.state,
        f.owner,
        "sell_everything",
        &json!({}),
        tools::Scope::Read,
    )
    .await;

    let error = refused.expect_err("the refusal");
    assert_eq!(error.code(), "unknown_tool");
}

/// Rewrites the schema snapshot; run with `--ignored` after a schema change.
#[test]
#[ignore = "rewrites the snapshot"]
fn write_the_schema_snapshot() {
    let text = serde_json::to_string_pretty(&tools::schemas()).expect("the schemas are JSON");
    std::fs::write("tests/snapshots/tools.json", format!("{text}\n"))
        .expect("the snapshot is writable");
}
