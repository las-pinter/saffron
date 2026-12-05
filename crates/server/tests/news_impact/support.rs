//! The fixture the news impact tests share: a configured mock provider, one
//! held instrument, and the helpers that drive the routes.

//! The provider stand-in and the fixture the news impact tests share.

use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicUsize, Ordering},
};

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
    news::{self, NewItem},
    prices::{self, Price},
};
use serde_json::{Value, json};

use crate::common::{self, TestApp, book_steps, portfolio_steps::portfolio};

/// The request bodies the mock provider received.
pub(crate) type Seen = Arc<Mutex<Vec<String>>>;

/// The answer the mock provider sends, as its content string.
pub(crate) type Reply = Arc<Mutex<String>>;

async fn chat(State((seen, reply)): State<(Seen, Reply)>, body: String) -> impl IntoResponse {
    seen.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(body);
    let content = reply.lock().unwrap_or_else(PoisonError::into_inner).clone();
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
    pub seen: Seen,
    pub reply: Reply,
}

pub(crate) async fn fixture() -> Fixture {
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let reply: Reply = Arc::new(Mutex::new(reading("positive", 5)));
    let mock = Router::new()
        .route("/chat/completions", post(chat))
        .with_state((Arc::clone(&seen), Arc::clone(&reply)));
    let base = serve(mock).await;
    fixture_against(&base, seen, reply).await
}

/// The same fixture, with the AI endpoint at `base`.
pub(crate) async fn fixture_against(base: &str, seen: Seen, reply: Reply) -> Fixture {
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
    prices::record(
        &app.state.pool,
        &Price {
            instrument_id: nokia,
            date: "2026-11-25".parse::<Date>().expect("a date"),
            close: "60".parse().expect("a close"),
            currency: "EUR".to_owned(),
            source: "yahoo".to_owned(),
            as_of: "2026-11-25T09:00:00Z".parse::<Timestamp>().expect("time"),
            checked_at: "2026-11-25T09:00:00Z".parse::<Timestamp>().expect("time"),
        },
    )
    .await
    .expect("a price");
    Fixture {
        app,
        cookie,
        portfolio,
        nokia,
        seen,
        reply,
    }
}

/// A model answer carrying one reading.
/// The replies a scripted provider sends, in order.
pub(crate) type Script = Arc<Mutex<Vec<Value>>>;

async fn scripted_chat(
    State((seen, script)): State<(Seen, Script)>,
    body: String,
) -> impl IntoResponse {
    seen.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(body);
    let reply = {
        let mut script = script.lock().unwrap_or_else(PoisonError::into_inner);
        if script.is_empty() {
            json!({ "content": reading("positive", 5) })
        } else {
            script.remove(0)
        }
    };
    let message = match (reply.get("tool_calls"), reply.get("content")) {
        (Some(calls), _) => json!({
            "role": "assistant", "content": null, "tool_calls": calls,
        }),
        (None, Some(content)) => json!({ "role": "assistant", "content": content }),
        _ => json!({ "role": "assistant", "content": "" }),
    };
    let body = json!({
        "model": "gpt-4.1",
        "choices": [{ "message": message }],
        "usage": { "prompt_tokens": 100, "completion_tokens": 50 },
    })
    .to_string();
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        body,
    )
}

/// A stand-in Exa that answers one fixed hit and counts its calls.
pub(crate) async fn exa() -> (String, Arc<AtomicUsize>) {
    async fn search(State(calls): State<Arc<AtomicUsize>>) -> axum::Json<serde_json::Value> {
        calls.fetch_add(1, Ordering::SeqCst);
        axum::Json(json!({
            "results": [{
                "title": "Nokia wins an order",
                "url": "https://example.test/nokia",
                "text": "The order is the largest this year.",
            }],
        }))
    }
    let calls = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route("/search", post(search))
        .with_state(Arc::clone(&calls));
    (serve(app).await, calls)
}

/// A fixture whose provider answers from `script`, with the admin search
/// switch on and Exa pointed at a stand-in.
pub(crate) async fn fixture_scripted(script: Vec<Value>) -> (Fixture, Arc<AtomicUsize>) {
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let reply: Reply = Arc::new(Mutex::new(String::new()));
    let script: Script = Arc::new(Mutex::new(script));
    let mock = Router::new()
        .route("/chat/completions", post(scripted_chat))
        .with_state((Arc::clone(&seen), script));
    let base = serve(mock).await;
    let f = fixture_against(&base, seen, reply).await;
    let (exa_base, calls) = exa().await;
    let saved = f
        .app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({
            "ai_exa_key": "exa-test",
            "ai_exa_base": exa_base,
            "ai_scheduled_search": true,
        }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    (f, calls)
}

pub(crate) fn reading(sentiment: &str, impact: i64) -> String {
    format!(
        "{{\"summary\": \"The order lifts the outlook.\", \"sentiment\": \
         \"{sentiment}\", \"impact\": {impact}, \"confidence\": \"high\"}}"
    )
}

/// Stores one news item naming Nokia and returns its id.
pub(crate) async fn story(f: &Fixture, title: &str) -> i64 {
    let item = NewItem {
        source: "nasdaq".to_owned(),
        source_id: None,
        url: "https://example.test/story".to_owned(),
        title: title.to_owned(),
        summary: Some("The company won a network order.".to_owned()),
        category: None,
        publisher: None,
        published_at: "2026-11-24T09:00:00Z".to_owned(),
        published_day: "2026-11-24".to_owned(),
    };
    let (id, _) = news::store(&f.app.state.pool, &item, "2026-11-24T10:00:00Z")
        .await
        .expect("store the story");
    news::link(&f.app.state.pool, id, f.nokia)
        .await
        .expect("link the story");
    id
}

pub(crate) async fn add_rule(f: &Fixture, threshold: &str) {
    let reply = f
        .app
        .call(
            axum::http::Method::POST,
            &format!("/api/portfolios/{}/alerts/rules", f.portfolio),
        )
        .cookie(&f.cookie)
        .json(json!({ "kind": "news_impact", "threshold": threshold }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
}

/// Adds a news-impact rule and returns the reply.
pub(crate) async fn try_rule(f: &Fixture, body: Value) -> common::Reply {
    f.app
        .call(
            axum::http::Method::POST,
            &format!("/api/portfolios/{}/alerts/rules", f.portfolio),
        )
        .cookie(&f.cookie)
        .json(body)
        .send()
        .await
}

pub(crate) async fn run(f: &Fixture) -> Value {
    let reply = f
        .app
        .call(
            axum::http::Method::POST,
            &format!("/api/portfolios/{}/news/impact/run", f.portfolio),
        )
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()
}

pub(crate) async fn inbox(f: &Fixture) -> Vec<Value> {
    let reply = f
        .app
        .get(&format!("/api/portfolios/{}/alerts", f.portfolio))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json().as_array().expect("a list").clone()
}

pub(crate) async fn news_list(f: &Fixture) -> Vec<Value> {
    let reply = f
        .app
        .get(&format!("/api/portfolios/{}/news", f.portfolio))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json().as_array().expect("a list").clone()
}
