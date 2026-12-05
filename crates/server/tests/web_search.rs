//! The ask box's optional web search: the setting, the provider's capability,
//! and the pages an answer cites.

use std::sync::{Arc, Mutex, PoisonError};

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, Method, StatusCode, header},
    response::IntoResponse,
    routing::post,
};
use serde_json::{Value, json};

mod common;

use common::{TestApp, portfolio_steps::portfolio};

type Seen = Arc<Mutex<Vec<String>>>;

/// An Anthropic-shaped mock that cites one page in every answer.
async fn anthropic_reply(State(seen): State<Seen>, body: String) -> impl IntoResponse {
    let asked: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let searched = asked["tools"].as_array().is_some_and(|tools| {
        tools
            .iter()
            .any(|tool| tool["type"] == "web_search_20260209")
    });
    seen.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(body);
    // The mock cites a page only when it was given the search tool, as a model would.
    let text = if searched {
        json!({
            "type": "text",
            "text": "Nokia rose after the quarterly report.",
            "citations": [{
                "type": "web_search_result_location",
                "url": "https://example.com/nokia",
                "title": "Nokia beats estimates",
            }],
        })
    } else {
        json!({ "type": "text", "text": "Nokia is held." })
    };
    let reply = json!({
        "model": "claude-sonnet-5-5",
        "content": [text],
        "usage": {
            "input_tokens": 20,
            "output_tokens": 10,
            "server_tool_use": { "web_search_requests": u64::from(searched) },
        },
    })
    .to_string();
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        reply,
    )
}

/// An Anthropic-shaped mock whose searched reply pauses, having billed the search.
async fn paused_reply(State(seen): State<Seen>, body: String) -> impl IntoResponse {
    seen.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(body);
    let reply = json!({
        "model": "claude-sonnet-5-5",
        "stop_reason": "pause_turn",
        "content": [{ "type": "server_tool_use", "id": "srv-1", "name": "web_search" }],
        "usage": { "input_tokens": 20, "output_tokens": 10,
                   "server_tool_use": { "web_search_requests": 1 } },
    })
    .to_string();
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        reply,
    )
}

/// An Anthropic-shaped mock that answers without searching, even when offered the tool.
async fn plain_reply(State(seen): State<Seen>, body: String) -> impl IntoResponse {
    seen.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(body);
    let reply = json!({
        "model": "claude-sonnet-5-5",
        "content": [{ "type": "text", "text": "Nokia is held." }],
        "usage": { "input_tokens": 20, "output_tokens": 10,
                   "server_tool_use": { "web_search_requests": 0 } },
    })
    .to_string();
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        reply,
    )
}

/// An OpenAI-compatible mock, for the provider without search.
async fn openai_reply() -> impl IntoResponse {
    let reply = json!({
        "model": "gpt-4.1",
        "choices": [{ "message": { "role": "assistant", "content": "Nokia is held." } }],
        "usage": { "prompt_tokens": 10, "completion_tokens": 5 },
    })
    .to_string();
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        reply,
    )
}

/// An Anthropic mock that asks for a grounding tool on its first round and
/// cites two pages over the two rounds, one of them twice.
async fn two_rounds(State(seen): State<Seen>, body: String) -> impl IntoResponse {
    let asked: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let searched = asked["tools"].as_array().is_some_and(|tools| {
        tools
            .iter()
            .any(|tool| tool["type"] == "web_search_20260209")
    });
    let round = {
        let mut seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.push(body);
        seen.len()
    };
    let citation = |url: &str| {
        json!({
            "type": "web_search_result_location",
            "url": url,
            "title": "A page",
        })
    };
    let reply = if round == 1 {
        json!({
            "model": "claude-sonnet-5-5",
            "content": [
                { "type": "text", "text": "Let me check the price.",
                  "citations": [citation("https://example.com/first")] },
                { "type": "tool_use", "id": "call-1", "name": "prices",
                  "input": { "instrument_id": 1 } },
            ],
            "usage": { "input_tokens": 20, "output_tokens": 5,
                       "server_tool_use": { "web_search_requests": u64::from(searched) } },
        })
    } else {
        json!({
            "model": "claude-sonnet-5-5",
            "content": [
                { "type": "text", "text": "Nokia is held.",
                  "citations": [citation("https://example.com/first"),
                                citation("https://example.com/second")] },
            ],
            "usage": { "input_tokens": 30, "output_tokens": 10 },
        })
    }
    .to_string();
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        reply,
    )
}

/// An Anthropic mock that records the API version header of the call.
async fn versioned(
    State(seen): State<Seen>,
    headers: HeaderMap,
    _body: String,
) -> impl IntoResponse {
    let version = headers
        .get("anthropic-version")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("<none>")
        .to_owned();
    seen.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(version);
    let reply = json!({
        "model": "claude-sonnet-5-5",
        "content": [{ "type": "text", "text": "Nokia is held." }],
        "usage": { "input_tokens": 20, "output_tokens": 10 },
    })
    .to_string();
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        reply,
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

struct Fixture {
    app: TestApp,
    cookie: String,
    portfolio: i64,
    seen: Seen,
}

/// An app whose Anthropic provider points at `mock` and names `model`.
async fn at_mock(mock: Router, seen: Seen, model: &str) -> Fixture {
    let base = serve(mock).await;
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let configured = app
        .call(Method::PATCH, "/api/settings")
        .cookie(&cookie)
        .json(json!({
            "ai_provider": "anthropic",
            "ai_anthropic_base": base,
            "ai_anthropic_model": model,
            "ai_anthropic_key": "sk-test-key",
        }))
        .send()
        .await;
    assert_eq!(configured.status, StatusCode::OK, "{:?}", configured.json());
    let id = portfolio(&app, &cookie, "Home").await;
    Fixture {
        app,
        cookie,
        portfolio: id.as_i64().expect("portfolio id"),
        seen,
    }
}

/// A fixture over one mock handler, with the default model.
macro_rules! fixture {
    ($handler:expr) => {
        fixture!($handler, "claude-sonnet-5-5")
    };
    ($handler:expr, $model:expr) => {{
        let seen: Seen = Arc::new(Mutex::new(Vec::new()));
        let mock = Router::new()
            .route("/v1/messages", post($handler))
            .with_state(Arc::clone(&seen));
        at_mock(mock, seen, $model).await
    }};
}

/// An app whose Anthropic provider points at a citing mock.
async fn anthropic() -> Fixture {
    fixture!(anthropic_reply)
}

async fn ask(f: &Fixture, search: bool) -> common::Reply {
    f.app
        .call(
            Method::POST,
            &format!("/api/portfolios/{}/ask", f.portfolio),
        )
        .cookie(&f.cookie)
        .json(json!({ "question": "What is Nokia doing?", "search": search }))
        .send()
        .await
}

async fn set_search(f: &Fixture, enabled: bool) {
    let reply = f
        .app
        .call(Method::PATCH, "/api/ai/web_search")
        .cookie(&f.cookie)
        .json(json!({ "enabled": enabled }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
}

#[tokio::test]
async fn the_option_is_off_until_the_user_switches_it_on() {
    let f = anthropic().await;

    let status = f.app.get("/api/ai/status").cookie(&f.cookie).send().await;
    assert_eq!(status.json()["web_search"], json!(false));
    assert_eq!(status.json()["web_search_available"], json!(true));

    let refused = ask(&f, true).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(refused.json()["error"], "search_not_enabled");
    assert!(
        f.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty(),
        "no provider call is spent on a refused search"
    );
}

#[tokio::test]
async fn a_searched_answer_names_the_pages_it_used() {
    let f = anthropic().await;
    set_search(&f, true).await;

    let reply = ask(&f, true).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(
        reply.json()["sources"],
        json!(["https://example.com/nokia"])
    );
    assert_eq!(
        reply.json()["answer"],
        "Nokia rose after the quarterly report."
    );
    let filings: Vec<String> =
        serde_json::from_value(reply.json()["tools"].clone()).expect("tools");
    assert!(filings.is_empty(), "no grounding tool was needed");

    let bodies = f
        .seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let sent: Value = serde_json::from_str(&bodies[0]).expect("the request body");
    assert!(
        sent["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .any(|tool| tool["type"] == "web_search_20260209"),
        "the search tool is offered: {sent}"
    );
}

#[tokio::test]
async fn an_anthropic_question_offers_one_search_tool() {
    // The provider's own tool and Exa's function tool share the name
    // `web_search`; one request may offer only one, or the API rejects it.
    let f = anthropic().await;
    let saved = f
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({
            "ai_exa_key": "exa-test",
            "ai_exa_base": "http://127.0.0.1:9",
        }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    set_search(&f, true).await;

    let reply = ask(&f, true).await;

    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let bodies = f
        .seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let sent: Value = serde_json::from_str(&bodies[0]).expect("the request body");
    let searches = sent["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter(|tool| {
            tool["name"] == json!("web_search")
                || tool["type"]
                    .as_str()
                    .is_some_and(|kind| kind.starts_with("web_search"))
        })
        .count();
    assert_eq!(searches, 1, "one search route per question: {sent}");
}

/// What the ask calls of `f` cost, in call-log order.
async fn costs(f: &Fixture) -> Vec<String> {
    sqlx::query_scalar("SELECT cost_eur FROM ai_calls WHERE purpose = 'ask' ORDER BY id")
        .fetch_all(&f.app.state.pool)
        .await
        .expect("the call log")
}

#[tokio::test]
async fn a_search_adds_its_fee_and_a_plain_question_does_not() {
    let f = anthropic().await;
    set_search(&f, true).await;

    assert_eq!(ask(&f, true).await.status, StatusCode::OK);
    assert_eq!(ask(&f, false).await.status, StatusCode::OK);

    let costs = costs(&f).await;
    let searched: f64 = costs[0].parse().expect("a cost");
    let plain: f64 = costs[1].parse().expect("a cost");
    assert!(
        (searched - plain - 0.01).abs() < 0.000_001,
        "one search adds 0.01 EUR: {searched} against {plain}"
    );
}

#[tokio::test]
async fn a_request_that_does_not_search_pays_no_fee() {
    let f = fixture!(plain_reply);
    set_search(&f, true).await;

    assert_eq!(ask(&f, true).await.status, StatusCode::OK);
    assert_eq!(ask(&f, false).await.status, StatusCode::OK);

    let costs = costs(&f).await;
    let opted: f64 = costs[0].parse().expect("a cost");
    let plain: f64 = costs[1].parse().expect("a cost");
    assert!(
        (opted - plain).abs() < 0.000_000_1,
        "a search that never ran costs nothing: {opted} against {plain}"
    );
}

#[tokio::test]
async fn a_paused_search_still_costs_its_fee() {
    let f = fixture!(paused_reply);
    set_search(&f, true).await;

    let refused = ask(&f, true).await;
    assert_eq!(
        refused.status,
        StatusCode::BAD_GATEWAY,
        "{:?}",
        refused.json()
    );

    let cost: f64 = costs(&f)
        .await
        .first()
        .expect("the logged call")
        .parse()
        .expect("a cost");
    assert!(
        cost >= 0.01,
        "the billed search reaches the cap even when the reply pauses: {cost}"
    );
}

/// An Anthropic mock that refuses the search tool, as a model without one does.
async fn refuses_search(State(seen): State<Seen>, body: String) -> impl IntoResponse {
    let asked: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let searched = asked["tools"].as_array().is_some_and(|tools| {
        tools
            .iter()
            .any(|tool| tool["type"] == "web_search_20260209")
    });
    seen.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(body);
    if searched {
        let refusal = json!({
            "type": "error",
            "error": {
                "type": "invalid_request_error",
                "message": "tools.1.web_search_20260209: unsupported tool type for this model",
            },
        })
        .to_string();
        return (
            StatusCode::BAD_REQUEST,
            [(header::CONTENT_TYPE, "application/json")],
            refusal,
        );
    }
    let reply = json!({
        "model": "claude-3-haiku-20240307",
        "content": [{ "type": "text", "text": "Nokia is held." }],
        "usage": { "input_tokens": 20, "output_tokens": 10 },
    })
    .to_string();
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        reply,
    )
}

#[tokio::test]
async fn a_model_that_refuses_the_search_tool_says_so() {
    let f = fixture!(refuses_search, "claude-3-haiku-20240307");

    // Capability is the wire format's: the model decides when it answers.
    let status = f.app.get("/api/ai/status").cookie(&f.cookie).send().await;
    assert_eq!(status.json()["web_search_available"], json!(true));

    set_search(&f, true).await;
    let refused = ask(&f, true).await;
    assert_eq!(
        refused.status,
        StatusCode::BAD_REQUEST,
        "{:?}",
        refused.json()
    );
    assert_eq!(refused.json()["error"], "search_unavailable");

    // A question that does not search still reaches the model.
    let plain = ask(&f, false).await;
    assert_eq!(plain.status, StatusCode::OK, "{:?}", plain.json());

    let failures: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ai_calls WHERE status = 'error' AND error_code = 'search_unavailable'",
    )
    .fetch_one(&f.app.state.pool)
    .await
    .expect("the call log");
    assert_eq!(failures, 1, "the refused search is logged");
}

#[tokio::test]
async fn a_plain_question_never_offers_the_search_tool() {
    let f = anthropic().await;
    set_search(&f, true).await;

    let reply = ask(&f, false).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(reply.json()["sources"], json!([]));

    let bodies = f
        .seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let sent: Value = serde_json::from_str(&bodies[0]).expect("the request body");
    assert!(
        sent["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .all(|tool| tool["type"].is_null()),
        "only the grounding tools are offered: {sent}"
    );
}

#[tokio::test]
async fn a_provider_without_search_says_so() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let mock = Router::new().route("/chat/completions", post(openai_reply));
    let base = serve(mock).await;
    let configured = app
        .call(Method::PATCH, "/api/settings")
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
    let f = Fixture {
        app,
        cookie,
        portfolio: id.as_i64().expect("portfolio id"),
        seen: Arc::new(Mutex::new(Vec::new())),
    };
    set_search(&f, true).await;

    let status = f.app.get("/api/ai/status").cookie(&f.cookie).send().await;
    assert_eq!(status.json()["web_search_available"], json!(false));
    assert_eq!(status.json()["web_search"], json!(true));

    let refused = ask(&f, true).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    assert_eq!(refused.json()["error"], "search_unavailable");

    // An Exa key makes the switch available even though the provider has no
    // search of its own.
    let saved = f
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "ai_exa_key": "exa-test" }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    let status = f.app.get("/api/ai/status").cookie(&f.cookie).send().await;
    assert_eq!(status.json()["web_search_available"], json!(true));
}

#[tokio::test]
async fn a_searched_question_keeps_its_pages_across_the_rounds() {
    let f = fixture!(two_rounds);
    set_search(&f, true).await;

    let reply = ask(&f, true).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(
        reply.json()["sources"],
        json!(["https://example.com/first", "https://example.com/second"]),
        "both rounds' pages, each once"
    );

    let bodies = f
        .seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    assert_eq!(bodies.len(), 2, "one tool round, then the answer");
    let second: Value = serde_json::from_str(&bodies[1]).expect("the second body");
    assert!(
        second["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .all(|tool| tool["type"].is_null()),
        "only the first round searches: {second}"
    );

    let detail: String = sqlx::query_scalar(
        "SELECT detail FROM audit_log WHERE action = 'ask.question' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&f.app.state.pool)
    .await
    .expect("the audit entry");
    assert!(
        detail.contains("https://example.com/first")
            && detail.contains("https://example.com/second"),
        "the audit names the pages: {detail}"
    );
}

#[tokio::test]
async fn the_anthropic_call_names_the_current_api_version() {
    let f = fixture!(versioned);

    let reply = ask(&f, false).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());

    let versions = f
        .seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    assert_eq!(versions, vec!["2026-10-21".to_owned()]);
}
