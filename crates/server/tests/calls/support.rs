//! The fixture the call tests share: a configured mock provider with a queue of
//! answers, one held instrument, and a priced benchmark.

use std::sync::{Arc, Mutex, PoisonError};

use axum::{
    Router,
    extract::State,
    http::{StatusCode, header},
    response::IntoResponse,
    routing::post,
};
use jiff::{Timestamp, civil::Date};
use saffron_core::instrument::InstrumentKind;
use saffron_db::{
    instruments::{self, NewInstrument, NewListing},
    prices::{self, Price},
};
use serde_json::{Value, json};

use crate::common::{self, TestApp, book_steps, portfolio_steps::portfolio};

/// The request bodies the mock provider received.
pub(crate) type Seen = Arc<Mutex<Vec<String>>>;

/// The answers the mock provider sends, in order; the last one repeats.
pub(crate) type Replies = Arc<Mutex<Vec<String>>>;

async fn chat(State((seen, replies)): State<(Seen, Replies)>, body: String) -> impl IntoResponse {
    seen.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(body);
    let content = {
        let mut replies = replies.lock().unwrap_or_else(PoisonError::into_inner);
        if replies.len() > 1 {
            replies.remove(0)
        } else {
            replies.first().cloned().unwrap_or_default()
        }
    };
    let body = json!({
        "model": "gpt-4.1",
        "choices": [{ "message": { "role": "assistant", "content": content } }],
        "usage": { "prompt_tokens": 100, "completion_tokens": 50 },
    })
    .to_string();
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        body,
    )
}

pub(crate) async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind the mock");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{address}")
}

pub(crate) struct Fixture {
    pub app: TestApp,
    pub cookie: String,
    pub portfolio: i64,
    pub nokia: i64,
    pub world: i64,
    pub seen: Seen,
    pub replies: Replies,
}

pub(crate) async fn fixture() -> Fixture {
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let replies: Replies = Arc::new(Mutex::new(vec![call_answer()]));
    let mock = Router::new()
        .route("/chat/completions", post(chat))
        .with_state((Arc::clone(&seen), Arc::clone(&replies)));
    let base = serve(mock).await;
    fixture_against(&base, seen, replies).await
}

/// The same fixture, with the AI endpoint at `base`.
pub(crate) async fn fixture_against(base: &str, seen: Seen, replies: Replies) -> Fixture {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let configured = app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&cookie)
        .json(json!({
            "ai_provider": "openai",
            "ai_openai_base": base,
            "ai_openai_model": "gpt-4.1",
        }))
        .send()
        .await;
    assert_eq!(configured.status, StatusCode::OK, "{:?}", configured.json());
    let id = portfolio(&app, &cookie, "Home").await;
    let portfolio = id.as_i64().expect("portfolio id");
    let account = book_steps::account(
        &app,
        &cookie,
        &id,
        json!({ "name": "Book", "kind": "book_entry", "currency": "EUR", "tracks_cash": true }),
    )
    .await;
    let nokia = listed(
        &app,
        InstrumentKind::Stock,
        "Nokia",
        "NOKIA.HE",
        "Helsinki",
        "Europe/Helsinki",
    )
    .await;
    let world = listed(
        &app,
        InstrumentKind::Etf,
        "World",
        "WORLD.DE",
        "Xetra",
        "Europe/Berlin",
    )
    .await;
    book_steps::record(
        &app,
        &cookie,
        &id,
        book_steps::deposit(account, "2026-11-20", "1000"),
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
    let benchmark = app
        .call(
            axum::http::Method::PUT,
            &format!("/api/portfolios/{portfolio}/benchmark"),
        )
        .cookie(&cookie)
        .json(json!({ "instrument_id": world }))
        .send()
        .await;
    assert_eq!(benchmark.status, StatusCode::OK, "{:?}", benchmark.json());
    price(&app, nokia, "2026-10-25", "50").await;
    price(&app, nokia, "2026-11-25", "60").await;
    price(&app, world, "2026-10-25", "98").await;
    price(&app, world, "2026-11-25", "100").await;
    Fixture {
        app,
        cookie,
        portfolio,
        nokia,
        world,
        seen,
        replies,
    }
}

/// Creates one instrument with a listing and returns its id.
async fn listed(
    app: &TestApp,
    kind: InstrumentKind,
    name: &str,
    symbol: &str,
    exchange: &str,
    timezone: &str,
) -> i64 {
    instruments::create(
        &app.state.pool,
        NewInstrument {
            kind,
            name,
            isin: None,
            currency: "EUR",
        },
        NewListing {
            provider: "yahoo",
            symbol,
            exchange: Some(exchange),
            currency: "EUR",
            timezone: Some(timezone),
        },
        "2026-11-20T09:00:00Z".parse::<Timestamp>().expect("time"),
    )
    .await
    .expect("the instrument")
}

/// A model answer carrying one buy call.
pub(crate) fn call_answer() -> String {
    r#"{"call": "buy", "confidence": "high", "reasons": ["Beats the benchmark"],
        "invalidation": "Margins fall", "data_used": ["prices", "news"]}"#
        .to_owned()
}

pub(crate) async fn price(app: &TestApp, instrument_id: i64, day: &str, close: &str) {
    price_in(app, instrument_id, day, close, "EUR").await;
}

pub(crate) async fn price_in(
    app: &TestApp,
    instrument_id: i64,
    day: &str,
    close: &str,
    currency: &str,
) {
    prices::record(
        &app.state.pool,
        &Price {
            instrument_id,
            date: day.parse::<Date>().expect("a date"),
            close: close.parse().expect("a close"),
            currency: currency.to_owned(),
            source: "yahoo".to_owned(),
            as_of: format!("{day}T09:00:00Z")
                .parse::<Timestamp>()
                .expect("time"),
            checked_at: format!("{day}T09:00:00Z")
                .parse::<Timestamp>()
                .expect("time"),
        },
    )
    .await
    .expect("a price");
}

/// Asks for a call and returns the reply.
pub(crate) async fn ask(f: &Fixture) -> common::Reply {
    ask_instrument(f, f.nokia).await
}

pub(crate) async fn ask_instrument(f: &Fixture, instrument_id: i64) -> common::Reply {
    f.app
        .call(
            axum::http::Method::POST,
            &format!(
                "/api/portfolios/{}/instruments/{instrument_id}/call",
                f.portfolio
            ),
        )
        .cookie(&f.cookie)
        .send()
        .await
}

/// Reads the track record and returns its body.
pub(crate) async fn track(f: &Fixture) -> Value {
    let reply = f
        .app
        .get(&format!("/api/portfolios/{}/calls", f.portfolio))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()
}

pub(crate) fn seen_bodies(f: &Fixture) -> Vec<String> {
    f.seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}
