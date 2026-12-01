//! The MCP endpoint: tokens, the JSON-RPC methods, the tools, and the log.
//!
//! The file covers one feature and stays in the 301-500 line band of the
//! length policy without a split.

use axum::http::{Method, StatusCode};
use saffron_db::mcp as store;
use serde_json::{Value, json};

mod common;

use common::TestApp;
use common::portfolio_steps;

/// A fresh token for `cookie`, as the client would hold it.
async fn token(app: &TestApp, cookie: &str, name: &str) -> String {
    let reply = app
        .post("/api/mcp/tokens")
        .cookie(cookie)
        .json(json!({ "name": name }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()["token"]
        .as_str()
        .expect("the created token")
        .to_owned()
}

/// One JSON-RPC request against `/mcp` with `token`.
async fn rpc(app: &TestApp, token: &str, body: Value) -> common::Reply {
    app.call(Method::POST, "/mcp")
        .header("authorization", &format!("Bearer {token}"))
        .json(body)
        .send()
        .await
}

fn request(id: i64, method: &str, params: &Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

#[tokio::test]
async fn a_token_is_shown_once_and_listed_without_its_secret() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;

    let created = app
        .post("/api/mcp/tokens")
        .cookie(&cookie)
        .json(json!({ "name": "Desk" }))
        .send()
        .await;
    assert_eq!(created.status, StatusCode::CREATED);
    let body = created.json();
    let secret = body["token"].as_str().expect("the secret, once");
    assert_eq!(secret.len(), 43, "a 256-bit base64url token");

    let listed = app.get("/api/mcp/tokens").cookie(&cookie).send().await;
    assert_eq!(listed.status, StatusCode::OK);
    let listed = listed.json();
    assert_eq!(listed[0]["name"], "Desk");
    assert!(listed[0].get("token").is_none(), "the secret never returns");

    let refused = app
        .post("/api/mcp/tokens")
        .cookie(&cookie)
        .json(json!({ "name": "  " }))
        .send()
        .await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn an_agent_initializes_lists_the_tools_and_calls_one() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let secret = token(&app, &cookie, "Desk").await;
    let portfolio = portfolio_steps::portfolio(&app, &cookie, "Household").await;
    let id = portfolio.as_i64().expect("portfolio id");

    let initialized = rpc(&app, &secret, request(1, "initialize", &json!({}))).await;
    assert_eq!(initialized.status, StatusCode::OK);
    let result = initialized.json()["result"].clone();
    assert_eq!(result["serverInfo"]["name"], "saffron");
    assert!(result["capabilities"]["tools"].is_object());

    let listed = rpc(&app, &secret, request(2, "tools/list", &json!({}))).await;
    let tools = listed.json()["result"]["tools"]
        .as_array()
        .expect("the tool list")
        .clone();
    assert_eq!(tools.len(), 6);
    assert!(tools.iter().all(|tool| tool["inputSchema"].is_object()));

    let called = rpc(
        &app,
        &secret,
        request(
            3,
            "tools/call",
            &json!({ "name": "portfolio_summary", "arguments": { "portfolio_id": id } }),
        ),
    )
    .await;
    let result = called.json()["result"].clone();
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(
        result["structuredContent"]["source"],
        "saffron-book-and-prices"
    );
    assert!(result["content"][0]["text"].is_string());

    let calls = store::recent_calls(&app.state.pool, 1, 10)
        .await
        .expect("the log");
    assert_eq!(calls[0].tool, "portfolio_summary");
    assert_eq!(calls[0].outcome, "ok");
    let tokens = store::tokens(&app.state.pool, 1).await.expect("tokens");
    assert!(tokens[0].last_used_at.is_some(), "the token is marked used");
}

#[tokio::test]
async fn a_revoked_token_gets_401_with_the_bearer_scheme() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let secret = token(&app, &cookie, "Desk").await;
    let listed = app
        .get("/api/mcp/tokens")
        .cookie(&cookie)
        .send()
        .await
        .json();
    let token_id = listed[0]["id"].as_i64().expect("token id");

    let revoked = app
        .call(Method::DELETE, &format!("/api/mcp/tokens/{token_id}"))
        .cookie(&cookie)
        .send()
        .await;
    assert_eq!(revoked.status, StatusCode::NO_CONTENT);

    let refused = rpc(&app, &secret, request(1, "ping", &json!({}))).await;
    assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
    assert_eq!(refused.header("www-authenticate"), Some("Bearer"));
    assert_eq!(
        app.get("/api/mcp/tokens")
            .cookie(&cookie)
            .send()
            .await
            .json(),
        json!([])
    );
}

#[tokio::test]
async fn a_token_sees_only_its_users_portfolios() {
    let app = TestApp::new().await;
    let admin = app.setup_admin().await;
    let bobs_id = app.create_user(&admin, "bob").await;
    assert_ne!(bobs_id, 0);
    let bobs_cookie = portfolio_steps::sign_in(&app, "bob").await;
    let bobs_token = token(&app, &bobs_cookie, "Bobs agent").await;
    let admins_portfolio = portfolio_steps::portfolio(&app, &admin, "Admins").await;
    let his_portfolio = portfolio_steps::portfolio(&app, &bobs_cookie, "Bobs").await;

    let refused = rpc(
        &app,
        &bobs_token,
        request(
            1,
            "tools/call",
            &json!({
                "name": "portfolio_summary",
                "arguments": { "portfolio_id": admins_portfolio },
            }),
        ),
    )
    .await;
    let result = refused.json()["result"].clone();
    assert_eq!(result["isError"], true, "{result}");

    let allowed = rpc(
        &app,
        &bobs_token,
        request(
            2,
            "tools/call",
            &json!({
                "name": "portfolio_summary",
                "arguments": { "portfolio_id": his_portfolio },
            }),
        ),
    )
    .await;
    assert_eq!(allowed.json()["result"]["isError"], false);

    let calls = store::recent_calls(&app.state.pool, bobs_id, 10)
        .await
        .expect("the log");
    assert_eq!(
        calls
            .iter()
            .map(|call| call.outcome.as_str())
            .collect::<Vec<_>>(),
        vec!["ok", "not_found"]
    );
}

#[tokio::test]
async fn a_bad_envelope_answers_json_rpc_errors_and_notifications_get_202() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let secret = token(&app, &cookie, "Desk").await;

    let unknown = rpc(&app, &secret, request(1, "tools/nope", &json!({}))).await;
    assert_eq!(unknown.status, StatusCode::OK);
    assert_eq!(unknown.json()["error"]["code"], -32601);

    let no_tool = rpc(
        &app,
        &secret,
        request(2, "tools/call", &json!({ "name": "nope", "arguments": {} })),
    )
    .await;
    assert_eq!(no_tool.json()["error"]["code"], -32602);

    let not_json = app
        .call(Method::POST, "/mcp")
        .header("authorization", &format!("Bearer {secret}"))
        .raw_json("{not json")
        .send()
        .await;
    assert_eq!(not_json.json()["error"]["code"], -32700);

    let notification = rpc(
        &app,
        &secret,
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    )
    .await;
    assert_eq!(notification.status, StatusCode::ACCEPTED);

    let anonymous = app
        .call(Method::POST, "/mcp")
        .json(request(3, "ping", &json!({})))
        .send()
        .await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);

    // An id-bearing request with a foreign version is answered, not dropped.
    let wrong_version = rpc(
        &app,
        &secret,
        json!({ "jsonrpc": "1.0", "id": 4, "method": "ping" }),
    )
    .await;
    assert_eq!(wrong_version.json()["error"]["code"], -32600);

    // A refused tool name is still logged.
    let calls = store::recent_calls(&app.state.pool, 1, 10)
        .await
        .expect("the log");
    assert_eq!(calls[0].tool, "nope");
    assert_eq!(calls[0].outcome, "unknown_tool");
}

#[tokio::test]
async fn the_endpoint_refuses_other_methods_and_audits_its_tokens() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let listed = app.get("/mcp").send().await;
    assert_eq!(listed.status, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(listed.header("allow"), Some("POST"));
    let removed = app.call(Method::DELETE, "/mcp").send().await;
    assert_eq!(removed.status, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(removed.header("allow"), Some("POST"));

    let secret = token(&app, &cookie, "Desk").await;
    let id = app
        .get("/api/mcp/tokens")
        .cookie(&cookie)
        .send()
        .await
        .json()[0]["id"]
        .as_i64()
        .expect("token id");
    assert_eq!(
        app.call(Method::DELETE, &format!("/api/mcp/tokens/{id}"))
            .cookie(&cookie)
            .send()
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        rpc(&app, &secret, request(1, "ping", &json!({})))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );

    let actions: Vec<String> =
        sqlx::query_scalar("SELECT action FROM audit_log WHERE action LIKE 'mcp.%' ORDER BY id")
            .fetch_all(&app.state.pool)
            .await
            .expect("the audit log");
    assert_eq!(actions, vec!["mcp.token.create", "mcp.token.revoke"]);
}

#[tokio::test]
async fn a_foreign_origin_is_refused_and_a_null_id_is_answered() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let secret = token(&app, &cookie, "Desk").await;

    let foreign = app
        .call(Method::POST, "/mcp")
        .header("authorization", &format!("Bearer {secret}"))
        .origin(Some("https://evil.example"))
        .json(request(1, "ping", &json!({})))
        .send()
        .await;
    assert_eq!(foreign.status, StatusCode::FORBIDDEN);

    let same = app
        .call(Method::POST, "/mcp")
        .header("authorization", &format!("Bearer {secret}"))
        .json(request(2, "ping", &json!({})))
        .send()
        .await;
    assert_eq!(same.status, StatusCode::OK);

    // A null id is still an id: the client gets an answer.
    let answered = rpc(
        &app,
        &secret,
        json!({ "jsonrpc": "2.0", "id": null, "method": "ping" }),
    )
    .await;
    assert_eq!(answered.status, StatusCode::OK);
    assert!(answered.json().get("result").is_some());
}

#[tokio::test]
async fn a_disabled_users_token_stops_answering() {
    let app = TestApp::new().await;
    let admin = app.setup_admin().await;
    let bobs_id = app.create_user(&admin, "bob").await;
    let bobs_cookie = portfolio_steps::sign_in(&app, "bob").await;
    let bobs_token = token(&app, &bobs_cookie, "Bobs agent").await;
    assert_eq!(
        rpc(&app, &bobs_token, request(1, "ping", &json!({})))
            .await
            .status,
        StatusCode::OK
    );

    let disabled = app
        .post(&format!("/api/users/{bobs_id}/disable"))
        .cookie(&admin)
        .send()
        .await;
    assert_eq!(disabled.status, StatusCode::NO_CONTENT);

    assert_eq!(
        rpc(&app, &bobs_token, request(2, "ping", &json!({})))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
}
