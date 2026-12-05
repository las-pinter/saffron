//! The AI layer over HTTP: provider configuration, the call log, the monthly
//! cap, and the privacy mode.

mod common;

use std::sync::{Arc, Mutex, PoisonError};

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
    routing::post,
};
use common::TestApp;
use jiff::SignedDuration;
use rust_decimal::Decimal;
use saffron_ai::{ChatRequest, Message};
use saffron_server::ai::{Call, HoldingLine, complete};
use serde_json::{Value, json};

/// The request bodies the mock provider received.
type Seen = Arc<Mutex<Vec<String>>>;

/// The session, client, and User-Agent headers a mock `OpenCode` Go provider
/// received, beside each body.
type SeenGo = Arc<Mutex<Vec<(Option<String>, Option<String>, Option<String>, String)>>>;

const REPLY: &str = r#"{"model":"gpt-4.1",
  "choices":[{"message":{"role":"assistant","content":"Buy less."}}],
  "usage":{"prompt_tokens":1000,"completion_tokens":500}}"#;

async fn chat(State(seen): State<Seen>, body: String) -> impl IntoResponse {
    seen.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(body);
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        REPLY,
    )
}

async fn chat_go(
    State(seen): State<SeenGo>,
    headers: HeaderMap,
    body: String,
) -> impl IntoResponse {
    let header_text = |name: &str| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    };
    seen.lock().unwrap_or_else(PoisonError::into_inner).push((
        header_text("x-opencode-session"),
        header_text("x-opencode-client"),
        header_text("user-agent"),
        body,
    ));
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        REPLY,
    )
}

async fn broken() -> impl IntoResponse {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        [(header::CONTENT_TYPE, "application/json")],
        r#"{"error":{"message":"the model is down"}}"#,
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

async fn provider() -> (String, Seen) {
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route("/chat/completions", post(chat))
        .with_state(Arc::clone(&seen));
    (serve(app).await, seen)
}

async fn failing_provider() -> String {
    serve(Router::new().route("/chat/completions", post(broken))).await
}

async fn go_provider() -> (String, SeenGo) {
    let seen: SeenGo = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route("/chat/completions", post(chat_go))
        .with_state(Arc::clone(&seen));
    (serve(app).await, seen)
}

async fn owner(app: &TestApp) -> i64 {
    sqlx::query_scalar("SELECT id FROM users ORDER BY id LIMIT 1")
        .fetch_one(&app.state.pool)
        .await
        .expect("the setup user")
}

async fn configure(app: &TestApp, cookie: &str, base: &str, extra: Value) {
    let mut body = json!({
        "ai_provider": "openai",
        "ai_openai_base": base,
        "ai_openai_model": "gpt-4.1",
    });
    for (key, value) in extra.as_object().expect("an object") {
        body[key] = value.clone();
    }
    let reply = app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(cookie)
        .json(body)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
}

fn request(system: Option<String>) -> ChatRequest {
    request_with_session(system, None)
}

fn request_with_session(system: Option<String>, session: Option<String>) -> ChatRequest {
    ChatRequest {
        system,
        session,
        messages: vec![Message::user("What should I do?")],
        tools: Vec::new(),
        max_tokens: 100,
        web_search: false,
    }
}

async fn call(
    app: &TestApp,
    user_id: i64,
    system: Option<String>,
) -> Result<String, (StatusCode, String)> {
    call_with_session(app, user_id, system, None).await
}

async fn call_with_session(
    app: &TestApp,
    user_id: i64,
    system: Option<String>,
    session: Option<String>,
) -> Result<String, (StatusCode, String)> {
    let reply = complete(
        &app.state,
        Call {
            user_id: Some(user_id),
            purpose: "ask",
            request: request_with_session(system, session),
        },
    )
    .await;
    match reply {
        Ok(response) => Ok(response.text),
        Err(error) => Err((error.status(), error.code().to_owned())),
    }
}

async fn get(app: &TestApp, cookie: &str, path: &str) -> Value {
    let reply = app.get(path).cookie(cookie).send().await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()
}

#[tokio::test]
async fn a_stored_endpoint_that_is_not_https_is_refused_on_read() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let (base, seen) = provider().await;
    configure(&app, &cookie, &base, json!({})).await;
    // An older build stored a remote plain-http endpoint; the key must not keep
    // crossing the network, so the read refuses it even though the write once
    // accepted it.
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES ('ai.openai_base', 'http://api.example.com')
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
    )
    .execute(&app.state.pool)
    .await
    .expect("the stored endpoint");

    // The status view still answers, so the form that repairs the setting can
    // be opened; it says why the provider cannot be used.
    let status = get(&app, &cookie, "/api/ai/status").await;
    assert_eq!(status["configured"], json!(false));
    assert_eq!(status["endpoint_error"], json!("insecure_url"));
    // A call is refused outright rather than sent to a plain-http endpoint.
    let owner = owner(&app).await;
    assert_eq!(
        call(&app, owner, None).await.expect_err("refused"),
        (StatusCode::BAD_REQUEST, "insecure_url".to_owned())
    );
    assert!(
        seen.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty(),
        "nothing is sent to a refused endpoint"
    );
}

#[tokio::test]
async fn a_stored_anthropic_endpoint_that_is_not_https_is_refused_on_read() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let reply = app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&cookie)
        .json(json!({
            "ai_provider": "anthropic",
            "ai_anthropic_model": "claude-sonnet-5-5",
            "ai_anthropic_key": "sk-test-key",
        }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES ('ai.anthropic_base', 'http://api.example.com')
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
    )
    .execute(&app.state.pool)
    .await
    .expect("the stored endpoint");

    let status = get(&app, &cookie, "/api/ai/status").await;
    assert_eq!(status["configured"], json!(false));
    assert_eq!(status["endpoint_error"], json!("insecure_url"));
}

#[tokio::test]
async fn opencode_go_sends_its_session_and_user_agent() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let (base, seen) = go_provider().await;
    let reply = app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&cookie)
        .json(json!({
            "ai_provider": "opencode-go",
            "ai_opencode_base": base,
            "ai_opencode_model": "a-go-model",
            "ai_opencode_key": "go-key",
        }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let owner = owner(&app).await;

    call_with_session(&app, owner, None, Some("conversation-1".to_owned()))
        .await
        .expect("the first round");
    call_with_session(&app, owner, None, Some("conversation-1".to_owned()))
        .await
        .expect("the second round");
    call_with_session(&app, owner, None, Some("conversation-2".to_owned()))
        .await
        .expect("another conversation");

    let seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
    assert_eq!(seen.len(), 3);
    let (session, client, user_agent, _) = &seen[0];
    assert_eq!(client.as_deref(), Some("saffron"));
    assert!(
        user_agent
            .as_deref()
            .is_some_and(|value| value.starts_with("saffron/")),
        "{user_agent:?}"
    );
    assert!(
        session
            .as_deref()
            .is_some_and(|value| value.starts_with("ses_")),
        "{session:?}"
    );
    assert_eq!(
        session, &seen[1].0,
        "the same conversation keeps its session"
    );
    assert_ne!(
        session, &seen[2].0,
        "another conversation gets its own session"
    );
}

#[tokio::test]
async fn the_startup_probe_finds_each_ai_key() {
    let app = TestApp::new().await;
    for (key, purpose) in [
        (
            saffron_server::ai::ANTHROPIC_KEY,
            saffron_server::ai::ANTHROPIC_KEY_PURPOSE,
        ),
        (
            saffron_server::ai::OPENAI_KEY,
            saffron_server::ai::OPENAI_KEY_PURPOSE,
        ),
        (
            saffron_server::ai::OPENCODE_KEY,
            saffron_server::ai::OPENCODE_KEY_PURPOSE,
        ),
        (
            saffron_server::search::settings::EXA_KEY,
            saffron_server::search::settings::EXA_KEY_PURPOSE,
        ),
    ] {
        sqlx::query("DELETE FROM settings WHERE key IN (?, ?, ?, ?)")
            .bind(saffron_server::ai::ANTHROPIC_KEY)
            .bind(saffron_server::ai::OPENAI_KEY)
            .bind(saffron_server::ai::OPENCODE_KEY)
            .bind(saffron_server::search::settings::EXA_KEY)
            .execute(&app.state.pool)
            .await
            .expect("clear the AI keys");
        sqlx::query("INSERT INTO settings (key, value) VALUES (?, 'v1:sealed')")
            .bind(key)
            .execute(&app.state.pool)
            .await
            .expect("store a sealed key");

        let found = saffron_server::secrets::stored_secret(&app.state.pool)
            .await
            .expect("the probe");

        assert_eq!(
            found,
            Some(("v1:sealed".to_owned(), purpose.to_owned())),
            "{key}"
        );
    }
}

#[tokio::test]
async fn the_spend_resets_at_the_local_month_start() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let owner = owner(&app).await;
    let (base, _seen) = provider().await;
    configure(&app, &cookie, &base, json!({})).await;

    call(&app, owner, None).await.expect("the call");
    let before = get(&app, &cookie, "/api/ai/status").await;
    assert_ne!(before["spent_eur"], json!("0"), "the call is counted");

    // The boundary is the installation's zone, not UTC: 2026-11-30T23:00Z is
    // December in Helsinki but still November in UTC, so a call recorded then
    // counts for the new local month.
    app.advance(SignedDuration::from_hours(24 * 5 + 11));
    call(&app, owner, None).await.expect("the december call");

    // Half an hour later UTC has crossed too; the December call still counts.
    app.advance(SignedDuration::from_secs(90 * 60));
    let reply = app
        .post("/api/auth/login")
        .json(json!({"username": "admin", "password": common::ADMIN_PASSWORD}))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let cookie = reply.session_cookie().expect("a session cookie");
    let after = get(&app, &cookie, "/api/ai/status").await;
    assert_ne!(
        after["spent_eur"],
        json!("0"),
        "the December call counts in December"
    );
}

#[tokio::test]
async fn a_stored_key_that_cannot_be_opened_is_an_error() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let reply = app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&cookie)
        .json(json!({
            "ai_provider": "anthropic",
            "ai_anthropic_model": "claude-sonnet-5-5",
            "ai_anthropic_key": "sk-test-key",
        }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    sqlx::query("UPDATE settings SET value = 'not a sealed key' WHERE key = 'ai.anthropic_key'")
        .execute(&app.state.pool)
        .await
        .expect("the stored key");

    let reply = app.get("/api/ai/status").cookie(&cookie).send().await;
    assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(reply.json()["error"], json!("internal"));
}

#[tokio::test]
async fn a_call_records_its_tokens_and_cost() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let owner = owner(&app).await;
    let (base, seen) = provider().await;
    configure(&app, &cookie, &base, json!({})).await;

    let answer = call(&app, owner, None).await.expect("the call");

    assert_eq!(answer, "Buy less.");
    assert_eq!(seen.lock().unwrap_or_else(PoisonError::into_inner).len(), 1);
    let calls = get(&app, &cookie, "/api/ai/calls").await;
    let first = &calls[0];
    assert_eq!(first["status"], json!("ok"));
    assert_eq!(first["input_tokens"], json!(1000));
    assert_eq!(first["output_tokens"], json!(500));
    assert_eq!(
        first["cost_eur"],
        json!(serde_json::to_value(Decimal::new(5495, 6)).expect("decimal"))
    );
    let status = get(&app, &cookie, "/api/ai/status").await;
    assert_eq!(status["configured"], json!(true));
    assert_eq!(status["spent_eur"], first["cost_eur"]);
}

#[tokio::test]
async fn a_spent_cap_refuses_the_call() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let owner = owner(&app).await;
    let (base, seen) = provider().await;
    configure(&app, &cookie, &base, json!({ "ai_cap_eur": "0" })).await;

    let refused = call(&app, owner, None).await;

    assert!(refused.is_err());
    let (status, body) = refused.expect_err("the refusal");
    assert_eq!(status, StatusCode::PAYMENT_REQUIRED);
    assert_eq!(body, "ai_cap_reached");
    assert_eq!(
        seen.lock().unwrap_or_else(PoisonError::into_inner).len(),
        0,
        "the cap stops the call before it is sent"
    );
    let calls = get(&app, &cookie, "/api/ai/calls").await;
    assert_eq!(calls[0]["status"], json!("refused"));
    assert_eq!(calls[0]["error_code"], json!("ai_cap_reached"));
}

#[tokio::test]
async fn a_private_prompt_sends_no_euro_amount() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let owner = owner(&app).await;
    let (base, seen) = provider().await;
    configure(&app, &cookie, &base, json!({})).await;
    let lines = vec![HoldingLine {
        name: "Nokia".to_owned(),
        value: Some(Decimal::new(123_456, 2)),
        weight: Some(Decimal::new(123, 1)),
    }];
    let open = saffron_server::ai::portfolio_context(&app.state, Some(owner), &lines, "EUR")
        .await
        .expect("context");
    assert!(open.contains("1234.56 EUR"), "{open}");
    let reply = app
        .call(axum::http::Method::PATCH, "/api/ai/privacy")
        .cookie(&cookie)
        .json(json!({ "enabled": true }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());

    let private = saffron_server::ai::portfolio_context(&app.state, Some(owner), &lines, "EUR")
        .await
        .expect("context");
    call(&app, owner, Some(private.clone()))
        .await
        .expect("the call");

    assert!(!private.contains("EUR"), "{private}");
    assert!(!private.contains("1234"), "{private}");
    assert!(private.contains("12.3%"), "{private}");
    let sent = seen.lock().unwrap_or_else(PoisonError::into_inner)[0].clone();
    assert!(!sent.contains("EUR"), "{sent}");
    assert!(!sent.contains("1234"), "{sent}");
    let status = get(&app, &cookie, "/api/ai/status").await;
    assert_eq!(status["privacy"], json!(true));

    // A scheduled job has no user to keep a setting for: it keeps the amounts.
    let job = saffron_server::ai::portfolio_context(&app.state, None, &lines, "EUR")
        .await
        .expect("context");
    assert!(job.contains("1234.56 EUR"), "{job}");
}

#[tokio::test]
async fn an_unconfigured_provider_is_refused() {
    let app = TestApp::new().await;

    // The refusal comes before any log row, so the user need not exist.
    let refused = call(&app, 1, None).await;

    let (status, body) = refused.expect_err("the refusal");
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body, "ai_not_configured");
}

#[tokio::test]
async fn a_provider_failure_is_logged() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let owner = owner(&app).await;
    let base = failing_provider().await;
    configure(&app, &cookie, &base, json!({})).await;

    let failed = call(&app, owner, None).await;

    let (status, body) = failed.expect_err("the failure");
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(body, "ai_unavailable");
    let calls = get(&app, &cookie, "/api/ai/calls").await;
    assert_eq!(calls[0]["status"], json!("error"));
    assert_eq!(calls[0]["error_code"], json!("ai_unavailable"));
}

#[derive(Clone)]
struct Slow {
    seen: Seen,
    go: Arc<tokio::sync::Notify>,
}

async fn slow_chat(State(slow): State<Slow>, body: String) -> impl IntoResponse {
    let first = {
        let mut seen = slow.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.push(body);
        seen.len() == 1
    };
    if first {
        slow.go.notified().await;
    }
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        REPLY,
    )
}

async fn slow_provider() -> (String, Slow) {
    let slow = Slow {
        seen: Arc::new(Mutex::new(Vec::new())),
        go: Arc::new(tokio::sync::Notify::new()),
    };
    let app = Router::new()
        .route("/chat/completions", post(slow_chat))
        .with_state(slow.clone());
    (serve(app).await, slow)
}

#[tokio::test]
async fn one_gate_lets_one_call_pass_the_cap() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let owner = owner(&app).await;
    let (base, slow) = slow_provider().await;
    configure(&app, &cookie, &base, json!({ "ai_cap_eur": "0.005495" })).await;
    let state = app.state.clone();
    let first = tokio::spawn(async move {
        complete(
            &state,
            Call {
                user_id: Some(owner),
                purpose: "ask",
                request: request(None),
            },
        )
        .await
    });
    while slow
        .seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_empty()
    {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let state = app.state.clone();
    let second = tokio::spawn(async move {
        complete(
            &state,
            Call {
                user_id: Some(owner),
                purpose: "ask",
                request: request(None),
            },
        )
        .await
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    slow.go.notify_waiters();

    assert!(first.await.expect("join").is_ok());
    let refused = second.await.expect("join").expect_err("the second call");
    assert_eq!(refused.code(), "ai_cap_reached");
    assert_eq!(
        slow.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len(),
        1
    );
}

#[tokio::test]
async fn an_unpriced_model_is_marked_and_costs_nothing() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let owner = owner(&app).await;
    let (base, _) = provider().await;
    configure(&app, &cookie, &base, json!({ "ai_openai_model": "llama3" })).await;

    call(&app, owner, None).await.expect("the call");

    let calls = get(&app, &cookie, "/api/ai/calls").await;
    assert_eq!(calls[0]["price_known"], json!(false));
    assert_eq!(
        calls[0]["cost_eur"],
        json!(serde_json::to_value(Decimal::ZERO).expect("decimal"))
    );
}

#[tokio::test]
async fn an_administrator_reads_every_call() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let owner = owner(&app).await;
    let (base, _) = provider().await;
    configure(&app, &cookie, &base, json!({})).await;
    call(&app, owner, None).await.expect("the owner call");
    complete(
        &app.state,
        Call {
            user_id: None,
            purpose: "digest",
            request: request(None),
        },
    )
    .await
    .expect("the job call");

    let own = get(&app, &cookie, "/api/ai/calls").await;
    let all = get(&app, &cookie, "/api/ai/calls?all=true").await;

    assert_eq!(own.as_array().expect("a list").len(), 1, "{own}");
    assert_eq!(own[0]["user_id"], json!(owner));
    let all = all.as_array().expect("a list");
    assert_eq!(all.len(), 2);
    let digest = all
        .iter()
        .find(|item| item["purpose"] == json!("digest"))
        .expect("the job call");
    assert_eq!(digest["user_id"], json!(null));
    let asked = all
        .iter()
        .find(|item| item["purpose"] == json!("ask"))
        .expect("the owner call");
    assert_eq!(asked["user_id"], json!(owner));
}

#[tokio::test]
async fn old_calls_are_pruned_once_a_day() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let (base, _) = provider().await;
    configure(&app, &cookie, &base, json!({})).await;
    let old = saffron_db::ai_calls::Entry {
        at: "2025-01-01T09:00:00Z",
        user_id: None,
        provider: "openai",
        model: "gpt-4.1",
        purpose: "digest",
        input_tokens: 1,
        output_tokens: 1,
        cost_eur: Decimal::ONE,
        duration_ms: 1,
        status: saffron_db::ai_calls::Status::Ok,
        error_code: None,
        price_known: true,
    };
    saffron_db::ai_calls::record(&app.state.pool, &old)
        .await
        .expect("the old call");
    let now = app.state.clock.now();

    let gone = saffron_server::ai::prune(&app.state, now)
        .await
        .expect("prune");
    let again = saffron_server::ai::prune(&app.state, now)
        .await
        .expect("prune again");

    assert_eq!(gone, 1);
    assert_eq!(again, 0, "the prune runs once a day");
}
