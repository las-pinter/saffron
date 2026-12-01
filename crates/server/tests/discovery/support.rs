//! The fixture the discovery tests share: a mock provider whose replies are
//! scripted, instruments with prices, and the app.

use std::sync::{Arc, Mutex, PoisonError};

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

use crate::common::{Reply, TestApp};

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
            json!("No reply scripted.")
        } else {
            replies.remove(0)
        }
    };
    let content = reply.get("content").cloned().unwrap_or(json!(""));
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

async fn serve(app: Router) -> String {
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
    pub seen: Seen,
    pub replies: Replies,
}

/// An app with a mock provider configured, one portfolio, and no book.
pub(crate) async fn fixture() -> Fixture {
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let replies: Replies = Arc::new(Mutex::new(Vec::new()));
    let mock = Router::new()
        .route("/chat/completions", post(chat))
        .with_state((Arc::clone(&seen), Arc::clone(&replies)));
    let base = serve(mock).await;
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
    let id = crate::common::portfolio_steps::portfolio(&app, &cookie, "Home").await;
    Fixture {
        portfolio: id.as_i64().expect("portfolio id"),
        app,
        cookie,
        seen,
        replies,
    }
}

/// Creates an instrument with one price per day given.
pub(crate) async fn instrument(
    app: &TestApp,
    name: &str,
    symbol: &str,
    closes: &[(&str, &str)],
) -> i64 {
    let id = instruments::create(
        &app.state.pool,
        NewInstrument {
            kind: InstrumentKind::Etf,
            name,
            isin: None,
            currency: "EUR",
        },
        NewListing {
            provider: "yahoo",
            symbol,
            exchange: Some("Xetra"),
            currency: "EUR",
            timezone: Some("Europe/Berlin"),
        },
        "2026-05-01T09:00:00Z".parse::<Timestamp>().expect("time"),
    )
    .await
    .expect("the instrument");
    for (day, close) in closes {
        prices::record(
            &app.state.pool,
            &Price {
                instrument_id: id,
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
    id
}

/// Alpha: a 10 percent gain over the window and no drawdown.
pub(crate) const ALPHA: &[(&str, &str)] = &[
    ("2026-05-25", "100"),
    ("2026-09-01", "110"),
    ("2026-11-24", "110"),
];

/// Beta: a 5 percent gain with a 10 percent drawdown on the way.
pub(crate) const BETA: &[(&str, &str)] = &[
    ("2026-05-25", "100"),
    ("2026-08-01", "110"),
    ("2026-09-01", "99"),
    ("2026-11-24", "105"),
];

pub(crate) async fn universe(f: &Fixture, instrument_id: i64, fee: Option<&str>) -> Reply {
    f.app
        .post("/api/universe")
        .cookie(&f.cookie)
        .json(json!({ "instrument_id": instrument_id, "fee_percent": fee }))
        .send()
        .await
}

pub(crate) async fn discover(f: &Fixture, cookie: &str) -> Value {
    let reply = f
        .app
        .get(&format!("/api/portfolios/{}/discover", f.portfolio))
        .cookie(cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()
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

/// Enables the daily AI review.
pub(crate) async fn enable_review(f: &Fixture) {
    let reply = f
        .app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "discovery_on": true }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
}
