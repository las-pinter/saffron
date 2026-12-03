//! The JSON-RPC side of the MCP endpoint: the methods and their results.

use saffron_db::{mcp as store, time};
use saffron_mcp::{Fault, PROTOCOL_VERSION};
use serde_json::{Value, json};

use crate::{
    error::ApiError,
    state::AppState,
    tools::{self, Scope},
};

/// Runs one method for the token's user.
pub async fn dispatch(
    state: &AppState,
    token: &store::Token,
    method: &str,
    params: &Value,
) -> Result<Value, Fault> {
    match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": { "name": "saffron", "version": env!("CARGO_PKG_VERSION") },
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_list(scope(token)) })),
        "tools/call" => call_tool(state, token, params).await,
        other => Err(Fault::unknown_method(other)),
    }
}

/// What the token may call.
fn scope(token: &store::Token) -> Scope {
    Scope::parse(&token.scope).unwrap_or(Scope::Read)
}

/// The tools as MCP lists them: the registry schema under its wire key.
fn tool_list(scope: Scope) -> Value {
    Value::Array(
        tools::definitions_for(scope)
            .into_iter()
            .map(|tool| {
                json!({
                    "name": tool.name,
                    "description": tool.description,
                    "inputSchema": tool.input_schema,
                })
            })
            .collect(),
    )
}

/// `tools/call`: runs the named tool and logs the outcome under the token.
async fn call_tool(state: &AppState, token: &store::Token, params: &Value) -> Result<Value, Fault> {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        record(state, token, "-", "invalid_params").await;
        return Err(Fault::invalid_params("tools/call needs a tool name"));
    };
    // A read-only token sees no write tool, so one it cannot call is unknown to it.
    let scope = scope(token);
    if !tools::names_for(scope).contains(&name) {
        record(state, token, name, "unknown_tool").await;
        return Err(Fault::invalid_params(format!(
            "there is no tool named {name:?}"
        )));
    }
    let arguments = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let called = tools::call(state, token.user_id, name, &arguments, scope).await;
    let (answer, outcome) = match called {
        Ok(answer) => (
            json!({
                "content": [{ "type": "text", "text": text_of(&answer) }],
                "structuredContent": answer,
                "isError": false,
            }),
            "ok".to_owned(),
        ),
        // A tool that cannot answer is a result the model reads, not a protocol fault.
        Err(error) => (failed(&error), error.code().to_owned()),
    };
    record(state, token, name, &outcome).await;
    Ok(answer)
}

/// Logs one call under its token and marks the token used; a log failure never
/// fails the call the agent asked for.
async fn record(state: &AppState, token: &store::Token, tool: &str, outcome: &str) {
    let now = time::to_text(state.clock.now());
    if let Err(error) =
        store::log_call(&state.pool, token.id, token.user_id, tool, outcome, &now).await
    {
        tracing::error!(%error, tool, "cannot log the MCP call");
    }
    if let Err(error) = store::touch(&state.pool, token.id, &now).await {
        tracing::error!(%error, "cannot mark the MCP token used");
    }
}

/// A tool's answer as the text an MCP client shows.
fn text_of(answer: &tools::Answer) -> String {
    serde_json::to_string(answer).unwrap_or_else(|_| "{}".to_owned())
}

/// A failed tool call, as an MCP result with `isError`.
fn failed(error: &ApiError) -> Value {
    json!({
        "content": [{ "type": "text", "text": error.to_string() }],
        "isError": true,
    })
}
