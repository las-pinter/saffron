//! The Exa search accounting: its price against the monthly cap, and its rows
//! in the AI call log.

mod common;

use std::{
    sync::{
        Arc,
        atomic::{AtomicU16, AtomicU64, AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    extract::State,
    http::{Method, StatusCode},
    response::IntoResponse,
    routing::post,
};
use common::TestApp;
use rust_decimal::Decimal;
use saffron_server::{ai, tools};
use serde_json::json;
use tokio::{net::TcpListener, task::JoinHandle};

/// A stand-in Exa that counts its calls and answers one fixed status.
#[derive(Default)]
struct Exa {
    calls: AtomicUsize,
    status: AtomicU16,
    /// How long one search waits, so two of them can overlap.
    delay_ms: AtomicU64,
}

async fn search(State(exa): State<Arc<Exa>>) -> impl IntoResponse {
    exa.calls.fetch_add(1, Ordering::SeqCst);
    let delay = exa.delay_ms.load(Ordering::SeqCst);
    if delay > 0 {
        tokio::time::sleep(Duration::from_millis(delay)).await;
    }
    let status = StatusCode::from_u16(exa.status.load(Ordering::SeqCst)).expect("a status");
    let body = if status.is_success() {
        json!({ "results": [{
            "title": "Nokia wins an order",
            "url": "https://example.test/nokia",
            "text": "The order is the largest this year.",
        }] })
    } else {
        json!({ "error": "the search failed" })
    };
    (status, axum::Json(body))
}

async fn serve_exa(status: u16, delay_ms: u64) -> (String, Arc<Exa>, JoinHandle<()>) {
    let exa = Arc::new(Exa::default());
    exa.status.store(status, Ordering::SeqCst);
    exa.delay_ms.store(delay_ms, Ordering::SeqCst);
    let app = Router::new()
        .route("/search", post(search))
        .with_state(Arc::clone(&exa));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("address");
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve");
    });
    (format!("http://{addr}"), exa, task)
}

struct Fixture {
    app: TestApp,
    user: i64,
}

async fn fixture(cap: &str, status: u16) -> (Fixture, Arc<Exa>, JoinHandle<()>) {
    fixture_with_delay(cap, status, 0).await
}

async fn fixture_with_delay(
    cap: &str,
    status: u16,
    delay_ms: u64,
) -> (Fixture, Arc<Exa>, JoinHandle<()>) {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let user: i64 = sqlx::query_scalar("SELECT id FROM users ORDER BY id LIMIT 1")
        .fetch_one(&app.state.pool)
        .await
        .expect("the setup user");
    let (base, exa, server) = serve_exa(status, delay_ms).await;
    let saved = app
        .call(Method::PATCH, "/api/settings")
        .cookie(&cookie)
        .json(json!({
            "ai_exa_key": "exa-test",
            "ai_exa_base": base,
            "ai_cap_eur": cap,
        }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    (Fixture { app, user }, exa, server)
}

fn search_input() -> serde_json::Value {
    json!({ "query": "nokia order" })
}

#[tokio::test]
async fn a_search_spends_its_price_against_the_month() {
    let (f, exa, server) = fixture("1", 200).await;
    let now = f.app.state.clock.now();

    let answer = tools::call(
        &f.app.state,
        f.user,
        "web_search",
        &search_input(),
        tools::Scope::Ai,
    )
    .await
    .expect("the search");
    server.abort();

    assert_eq!(answer.source, "exa");
    assert_eq!(answer.data[0]["url"], json!("https://example.test/nokia"));
    assert_eq!(exa.calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        ai::spent(&f.app.state, now).await.expect("the spend"),
        Decimal::new(5, 3),
        "one search costs the default 0.005 EUR"
    );
}

#[tokio::test]
async fn a_search_is_refused_once_the_cap_is_spent() {
    let (f, exa, server) = fixture("0.004", 200).await;
    let now = f.app.state.clock.now();

    let error = tools::call(
        &f.app.state,
        f.user,
        "web_search",
        &search_input(),
        tools::Scope::Ai,
    )
    .await
    .expect_err("the refusal");
    server.abort();

    assert_eq!(error.code(), "ai_cap_reached");
    assert_eq!(error.status(), StatusCode::PAYMENT_REQUIRED);
    assert_eq!(exa.calls.load(Ordering::SeqCst), 0, "nothing was searched");
    assert_eq!(
        ai::spent(&f.app.state, now).await.expect("the spend"),
        Decimal::ZERO
    );
    let status: String = sqlx::query_scalar("SELECT status FROM ai_calls WHERE purpose = 'search'")
        .fetch_one(&f.app.state.pool)
        .await
        .expect("the refused row");
    assert_eq!(status, "refused");
}

#[tokio::test]
async fn a_failed_search_costs_nothing_and_still_shows_in_the_log() {
    let (f, exa, server) = fixture("1", 500).await;
    let now = f.app.state.clock.now();

    let error = tools::call(
        &f.app.state,
        f.user,
        "web_search",
        &search_input(),
        tools::Scope::Ai,
    )
    .await
    .expect_err("the failure");
    server.abort();

    assert_eq!(error.code(), "search_unavailable");
    assert_eq!(exa.calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        ai::spent(&f.app.state, now).await.expect("the spend"),
        Decimal::ZERO
    );
    let (status, cost, code): (String, String, Option<String>) = sqlx::query_as(
        "SELECT status, cost_eur, error_code FROM ai_calls WHERE purpose = 'search'",
    )
    .fetch_one(&f.app.state.pool)
    .await
    .expect("the failed row");
    assert_eq!(status, "error");
    assert_eq!(cost, "0");
    assert_eq!(code.as_deref(), Some("search_unavailable"));
}

#[tokio::test]
async fn two_searches_cannot_both_spend_the_last_of_the_cap() {
    // One search fills the cap, and the stand-in answers slowly enough for both
    // calls to pass the check unless the gate is held across the search.
    let (f, exa, server) = fixture_with_delay("0.005", 200, 200).await;
    let now = f.app.state.clock.now();
    let input = search_input();

    let first = tools::call(&f.app.state, f.user, "web_search", &input, tools::Scope::Ai);
    let second = tools::call(&f.app.state, f.user, "web_search", &input, tools::Scope::Ai);
    let (first, second) = tokio::join!(first, second);
    server.abort();

    assert_eq!(
        [first.is_ok(), second.is_ok()],
        [true, false],
        "{first:?} {second:?}"
    );
    let refused = second.expect_err("the second search is refused");
    assert_eq!(refused.code(), "ai_cap_reached");
    assert_eq!(exa.calls.load(Ordering::SeqCst), 1, "one search runs");
    assert_eq!(
        ai::spent(&f.app.state, now).await.expect("the spend"),
        Decimal::new(5, 3),
        "the cap is not spent twice"
    );
}
