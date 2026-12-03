//! The MCP write tools and the token scope: a read token sees the read tools
//! alone; a write token adds and edits a transaction and enters a price, with
//! the editor rule and the audit entry the HTTP routes use.

use axum::http::{Method, StatusCode};
use saffron_core::instrument::InstrumentKind;
use saffron_db::mcp as store;
use serde_json::{Value, json};

mod common;

use common::{TestApp, book_steps, portfolio_steps};

/// A token of `scope` for `cookie`, as the client would hold it.
async fn token(app: &TestApp, cookie: &str, name: &str, scope: &str) -> Value {
    let reply = app
        .post("/api/mcp/tokens")
        .cookie(cookie)
        .json(json!({ "name": name, "scope": scope }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()
}

/// One JSON-RPC request against `/mcp`, with its answer.
async fn rpc(app: &TestApp, secret: &str, id: i64, method: &str, params: &Value) -> Value {
    let reply = app
        .call(Method::POST, "/mcp")
        .header("authorization", &format!("Bearer {secret}"))
        .json(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()
}

/// The names of the tools a token lists.
async fn listed(app: &TestApp, secret: &str) -> Vec<String> {
    let answer = rpc(app, secret, 1, "tools/list", &json!({})).await;
    answer["result"]["tools"]
        .as_array()
        .expect("the tool list")
        .iter()
        .map(|tool| tool["name"].as_str().expect("a name").to_owned())
        .collect()
}

/// Calls one tool and returns its result object.
async fn call(app: &TestApp, secret: &str, name: &str, arguments: Value) -> Value {
    rpc(
        app,
        secret,
        2,
        "tools/call",
        &json!({ "name": name, "arguments": arguments }),
    )
    .await["result"]
        .clone()
}

/// The number of stored rows matching a `SELECT COUNT(*)`.
async fn count(app: &TestApp, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(&app.state.pool)
        .await
        .expect("the count")
}

#[tokio::test]
async fn a_token_remembers_its_scope_and_refuses_another() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;

    assert_eq!(
        token(&app, &cookie, "Reader", "read").await["scope"],
        "read"
    );
    assert_eq!(
        token(&app, &cookie, "Writer", "write").await["scope"],
        "write"
    );

    // A token created without a scope is read-only.
    let plain = app
        .post("/api/mcp/tokens")
        .cookie(&cookie)
        .json(json!({ "name": "Plain" }))
        .send()
        .await;
    assert_eq!(plain.status, StatusCode::CREATED);
    assert_eq!(plain.json()["scope"], "read");

    let bad = app
        .post("/api/mcp/tokens")
        .cookie(&cookie)
        .json(json!({ "name": "Odd", "scope": "admin" }))
        .send()
        .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad.json()["error"], "invalid_scope");

    // The audit names the scope a token was minted with.
    assert_eq!(
        count(
            &app,
            "SELECT COUNT(*) FROM audit_log
             WHERE action = 'mcp.token.create' AND detail = 'scope write'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn a_read_token_lists_the_read_tools_alone() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let read = token(&app, &cookie, "Reader", "read").await["token"]
        .as_str()
        .expect("the secret")
        .to_owned();
    let write = token(&app, &cookie, "Writer", "write").await["token"]
        .as_str()
        .expect("the secret")
        .to_owned();

    let read_tools = listed(&app, &read).await;
    assert_eq!(read_tools.len(), 6, "{read_tools:?}");
    assert!(!read_tools.iter().any(|name| name == "add_transaction"));

    let write_tools = listed(&app, &write).await;
    assert_eq!(write_tools.len(), 9, "{write_tools:?}");
    for name in ["add_transaction", "edit_transaction", "enter_price"] {
        assert!(write_tools.iter().any(|tool| tool == name), "{name}");
    }
}

#[tokio::test]
async fn a_read_token_cannot_call_a_write_tool() {
    let house = portfolio_steps::household().await;
    let portfolio = portfolio_steps::portfolio(&house.app, &house.admin, "Household").await;
    let read = token(&house.app, &house.admin, "Reader", "read").await["token"]
        .as_str()
        .expect("the secret")
        .to_owned();

    let answer = rpc(
        &house.app,
        &read,
        3,
        "tools/call",
        &json!({
            "name": "add_transaction",
            "arguments": {
                "portfolio_id": portfolio,
                "account_id": 1,
                "kind": "deposit",
                "date": "2026-11-20",
                "amount": "100",
            },
        }),
    )
    .await;

    assert_eq!(answer["error"]["code"], -32602);
    assert!(
        answer["error"]["message"]
            .as_str()
            .expect("the message")
            .contains("no tool named"),
        "{answer}"
    );
    assert_eq!(
        count(&house.app, "SELECT COUNT(*) FROM transactions").await,
        0,
        "nothing was written"
    );
}

#[tokio::test]
async fn a_write_token_adds_a_transaction_and_audits_it() {
    let house = portfolio_steps::household().await;
    let portfolio = portfolio_steps::portfolio(&house.app, &house.admin, "Household").await;
    let account = book_steps::account(
        &house.app,
        &house.admin,
        &portfolio,
        json!({ "name": "Book", "kind": "book_entry", "currency": "EUR" }),
    )
    .await;
    let write = token(&house.app, &house.admin, "Writer", "write").await["token"]
        .as_str()
        .expect("the secret")
        .to_owned();

    let result = call(
        &house.app,
        &write,
        "add_transaction",
        json!({
            "portfolio_id": portfolio,
            "account_id": account,
            "kind": "deposit",
            "date": "2026-11-20",
            "amount": "1000",
        }),
    )
    .await;

    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(result["structuredContent"]["data"]["kind"], "deposit");
    assert_eq!(result["structuredContent"]["data"]["amount"], "1000");
    assert_eq!(
        count(&house.app, "SELECT COUNT(*) FROM transactions").await,
        1
    );
    assert_eq!(
        count(
            &house.app,
            "SELECT COUNT(*) FROM audit_log WHERE action = 'transaction.create'"
        )
        .await,
        1,
        "the write is audited"
    );
    let calls = store::recent_calls(&house.app.state.pool, 1, 10)
        .await
        .expect("the log");
    assert_eq!(calls[0].tool, "add_transaction");
    assert_eq!(calls[0].outcome, "ok");
}

#[tokio::test]
async fn a_write_token_replaces_a_transaction() {
    let house = portfolio_steps::household().await;
    let portfolio = portfolio_steps::portfolio(&house.app, &house.admin, "Household").await;
    let account = book_steps::account(
        &house.app,
        &house.admin,
        &portfolio,
        json!({ "name": "Book", "kind": "book_entry", "currency": "EUR" }),
    )
    .await;
    let stored = book_steps::record(
        &house.app,
        &house.admin,
        &portfolio,
        book_steps::deposit(account, "2026-11-20", "500"),
    )
    .await;
    let id = stored["id"].as_i64().expect("the transaction id");
    let write = token(&house.app, &house.admin, "Writer", "write").await["token"]
        .as_str()
        .expect("the secret")
        .to_owned();

    let result = call(
        &house.app,
        &write,
        "edit_transaction",
        json!({
            "portfolio_id": portfolio,
            "transaction_id": id,
            "account_id": account,
            "kind": "deposit",
            "date": "2026-11-20",
            "amount": "750",
        }),
    )
    .await;

    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(result["structuredContent"]["data"]["amount"], "750");
    assert_eq!(
        count(
            &house.app,
            "SELECT COUNT(*) FROM audit_log WHERE action = 'transaction.update'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn a_write_token_enters_a_manual_price() {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let nokia = book_steps::instrument(&app, "Nokia", InstrumentKind::Stock, "EUR").await;
    let write = token(&app, &cookie, "Writer", "write").await["token"]
        .as_str()
        .expect("the secret")
        .to_owned();

    let result = call(
        &app,
        &write,
        "enter_price",
        json!({ "instrument_id": nokia, "date": "2026-11-20", "close": "60" }),
    )
    .await;

    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(result["structuredContent"]["data"]["close"], "60");
    assert_eq!(result["structuredContent"]["data"]["source"], "manual");
    assert_eq!(
        count(
            &app,
            "SELECT COUNT(*) FROM audit_log WHERE action = 'price.manual'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn a_write_token_needs_the_editor_role() {
    let house = portfolio_steps::household().await;
    let portfolio = portfolio_steps::portfolio(&house.app, &house.admin, "Household").await;
    let shared =
        portfolio_steps::share(&house.app, &house.admin, &portfolio, "member", "viewer").await;
    assert_eq!(shared.status, StatusCode::NO_CONTENT, "{:?}", shared.json());
    let account = book_steps::account(
        &house.app,
        &house.admin,
        &portfolio,
        json!({ "name": "Book", "kind": "book_entry", "currency": "EUR" }),
    )
    .await;
    let write = token(&house.app, &house.member, "Writer", "write").await["token"]
        .as_str()
        .expect("the secret")
        .to_owned();

    let result = call(
        &house.app,
        &write,
        "add_transaction",
        json!({
            "portfolio_id": portfolio,
            "account_id": account,
            "kind": "deposit",
            "date": "2026-11-20",
            "amount": "100",
        }),
    )
    .await;

    assert_eq!(result["isError"], true, "{result}");
    assert!(
        result["content"][0]["text"]
            .as_str()
            .expect("the failure")
            .contains("editor role"),
        "{result}"
    );
    assert_eq!(
        count(&house.app, "SELECT COUNT(*) FROM transactions").await,
        0
    );
}

#[tokio::test]
async fn a_write_token_adds_and_edits_a_security() {
    let house = portfolio_steps::household().await;
    let portfolio = portfolio_steps::portfolio(&house.app, &house.admin, "Household").await;
    let account = book_steps::account(
        &house.app,
        &house.admin,
        &portfolio,
        json!({ "name": "Book", "kind": "book_entry", "currency": "EUR" }),
    )
    .await;
    let nokia = book_steps::instrument(&house.app, "Nokia", InstrumentKind::Stock, "EUR").await;
    let write = token(&house.app, &house.admin, "Writer", "write").await["token"]
        .as_str()
        .expect("the secret")
        .to_owned();

    let added = call(
        &house.app,
        &write,
        "add_transaction",
        json!({
            "portfolio_id": portfolio,
            "account_id": account,
            "kind": "buy",
            "date": "2026-11-20",
            "instrument_id": nokia,
            "quantity": "10",
            "price": "50",
        }),
    )
    .await;
    assert_eq!(added["isError"], false, "{added}");
    let id = added["structuredContent"]["data"]["id"]
        .as_i64()
        .expect("the transaction id");
    assert_eq!(
        added["structuredContent"]["data"]["instrument_id"], nokia,
        "the security is recorded"
    );

    let edited = call(
        &house.app,
        &write,
        "edit_transaction",
        json!({
            "portfolio_id": portfolio,
            "transaction_id": id,
            "account_id": account,
            "kind": "buy",
            "date": "2026-11-20",
            "instrument_id": nokia,
            "quantity": "12",
            "price": "50",
        }),
    )
    .await;
    assert_eq!(edited["isError"], false, "{edited}");
    assert_eq!(edited["structuredContent"]["data"]["quantity"], "12");
    assert_eq!(
        count(&house.app, "SELECT COUNT(*) FROM transactions").await,
        1
    );
}

#[tokio::test]
async fn a_write_token_refuses_an_archived_portfolio() {
    let house = portfolio_steps::household().await;
    let portfolio = portfolio_steps::portfolio(&house.app, &house.admin, "Household").await;
    let account = book_steps::account(
        &house.app,
        &house.admin,
        &portfolio,
        json!({ "name": "Book", "kind": "book_entry", "currency": "EUR" }),
    )
    .await;
    let write = token(&house.app, &house.admin, "Writer", "write").await["token"]
        .as_str()
        .expect("the secret")
        .to_owned();
    let archived = house
        .app
        .post(&format!("/api/portfolios/{portfolio}/archive"))
        .cookie(&house.admin)
        .send()
        .await;
    assert_eq!(archived.status, StatusCode::OK, "{:?}", archived.json());

    let result = call(
        &house.app,
        &write,
        "add_transaction",
        json!({
            "portfolio_id": portfolio,
            "account_id": account,
            "kind": "deposit",
            "date": "2026-11-20",
            "amount": "100",
        }),
    )
    .await;

    assert_eq!(result["isError"], true, "{result}");
    assert!(
        result["content"][0]["text"]
            .as_str()
            .expect("the failure")
            .contains("archived"),
        "{result}"
    );
    assert_eq!(
        count(&house.app, "SELECT COUNT(*) FROM transactions").await,
        0
    );
}
