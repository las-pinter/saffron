//! The fixture the digest and ask tests share: a mock provider whose replies are
//! scripted, one held instrument, and the app.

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
use jiff::Timestamp;
use saffron_core::instrument::InstrumentKind;
use saffron_db::{
    instruments::{self, NewInstrument, NewListing},
    prices::{self, Price},
};
use serde_json::{Value, json};

use crate::common::{self, TestApp, book_steps, portfolio_steps::portfolio};

/// The request bodies the mock provider received.
pub(crate) type Seen = Arc<Mutex<Vec<String>>>;

/// The replies the mock provider sends, in order.
pub(crate) type Replies = Arc<Mutex<Vec<Value>>>;

async fn chat(State((seen, replies)): State<(Seen, Replies)>, body: String) -> impl IntoResponse {
    seen.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(body);
    let reply = {
        let mut replies = replies.lock().unwrap_or_else(PoisonError::into_inner);
        if replies.is_empty() {
            json!({ "content": "No reply scripted." })
        } else {
            replies.remove(0)
        }
    };
    let message = match (reply.get("tool_calls"), reply.get("content")) {
        (Some(calls), _) => json!({
            "role": "assistant", "content": null, "tool_calls": calls,
        }),
        (None, Some(content)) => json!({ "role": "assistant", "content": content }),
        _ => json!({ "role": "assistant", "content": "" }),
    };
    let mut choice = json!({ "message": message });
    if let Some(finish) = reply.get("finish_reason") {
        choice["finish_reason"] = finish.clone();
    }
    let body = json!({
        "model": "gpt-4.1",
        "choices": [choice],
        "usage": { "prompt_tokens": 100, "completion_tokens": 50 },
    })
    .to_string();
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        body,
    )
}

/// A mock provider answering from `replies`; returns its base URL.
pub(crate) async fn provider(seen: Seen, replies: Replies) -> String {
    let mock = Router::new()
        .route("/chat/completions", post(chat))
        .with_state((seen, replies));
    serve(mock).await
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

/// A stand-in Exa that answers one fixed hit and counts its calls.
pub(crate) async fn exa() -> (String, Arc<AtomicUsize>) {
    exa_text("The order is the largest this year.").await
}

/// A stand-in Exa whose one hit carries `text`.
pub(crate) async fn exa_text(text: &str) -> (String, Arc<AtomicUsize>) {
    async fn search(
        State((calls, text)): State<(Arc<AtomicUsize>, String)>,
    ) -> axum::Json<serde_json::Value> {
        calls.fetch_add(1, Ordering::SeqCst);
        axum::Json(json!({
            "results": [{
                "title": "Nokia wins an order",
                "url": "https://example.test/nokia",
                "text": text,
            }],
        }))
    }
    let calls = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route("/search", post(search))
        .with_state((Arc::clone(&calls), text.to_owned()));
    (serve(app).await, calls)
}

pub(crate) struct Fixture {
    pub app: TestApp,
    pub cookie: String,
    pub portfolio: i64,
    pub seen: Seen,
    pub replies: Replies,
}

pub(crate) async fn fixture() -> Fixture {
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let replies: Replies = Arc::new(Mutex::new(Vec::new()));
    let mock = Router::new()
        .route("/chat/completions", post(chat))
        .with_state((Arc::clone(&seen), Arc::clone(&replies)));
    let base = serve(mock).await;
    fixture_against(&base, seen, replies).await
}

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
    for (day, close) in [("2026-11-24", "55"), ("2026-11-25", "60")] {
        prices::record(
            &app.state.pool,
            &Price {
                instrument_id: nokia,
                date: day.parse().expect("date"),
                close: close.parse().expect("close"),
                currency: "EUR".to_owned(),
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
    Fixture {
        app,
        cookie,
        portfolio,
        seen,
        replies,
    }
}

/// Scripts one text answer.
pub(crate) fn answer(text: &str) -> Value {
    json!({ "content": text })
}

/// Scripts one tool call.
pub(crate) fn tool_call(name: &str, arguments: &Value) -> Value {
    json!({
        "tool_calls": [{
            "id": format!("call-{name}"),
            "type": "function",
            "function": { "name": name, "arguments": arguments.to_string() },
        }],
    })
}

pub(crate) fn script(f: &Fixture, replies: Vec<Value>) {
    *f.replies.lock().unwrap_or_else(PoisonError::into_inner) = replies;
}

pub(crate) fn seen_bodies(f: &Fixture) -> Vec<String> {
    f.seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

pub(crate) async fn run_digest(f: &Fixture) -> common::Reply {
    f.app
        .call(
            axum::http::Method::POST,
            &format!("/api/portfolios/{}/digest/run", f.portfolio),
        )
        .cookie(&f.cookie)
        .send()
        .await
}

pub(crate) async fn ask(f: &Fixture, question: &str) -> common::Reply {
    f.app
        .call(
            axum::http::Method::POST,
            &format!("/api/portfolios/{}/ask", f.portfolio),
        )
        .cookie(&f.cookie)
        .json(json!({ "question": question }))
        .send()
        .await
}
