//! The MCP endpoint: the grounding tools for an AI agent, behind a per-user
//! bearer token, and the token screen of the web app. A read token reaches the
//! read tools alone; a write token also reaches the tools that change the book.

mod protocol;
mod tokens;

use axum::{
    Json, Router,
    extract::State,
    http::{
        HeaderMap, StatusCode,
        header::{AUTHORIZATION, WWW_AUTHENTICATE},
    },
    response::{IntoResponse, Response},
    routing::post,
};
use saffron_db::mcp as store;
use saffron_mcp::{error as rpc_error, result as rpc_result};
use serde_json::Value;

use crate::{auth::token::hash_token, error::ApiError, state::AppState};

pub use tokens::routes as token_routes;
pub use tokens::{CreatedTokenView, TokenView};

/// The `/mcp` route, mounted at the root rather than under `/api`.
pub fn routes() -> Router<AppState> {
    Router::new().route("/mcp", post(handle))
}

/// `POST /mcp`: one JSON-RPC request, answered for the token's user.
pub async fn handle(State(state): State<AppState>, headers: HeaderMap, body: String) -> Response {
    if !origin_allowed(&state, &headers) {
        return ApiError::forbidden("bad_origin", "the request comes from another origin")
            .into_response();
    }
    let token = match live_token(&state, &headers).await {
        Ok(Some(token)) => token,
        Ok(None) => return unauthorized(),
        Err(error) => return error.into_response(),
    };
    let Ok(request) = serde_json::from_str::<Value>(&body) else {
        return Json(rpc_error(&Value::Null, -32700, "the body is not JSON")).into_response();
    };
    let id = request.get("id").cloned();
    let method = request.get("method").and_then(Value::as_str);
    let params = request.get("params").cloned().unwrap_or(Value::Null);
    let envelope = request.get("jsonrpc").and_then(Value::as_str) == Some("2.0");
    // JSON-RPC 2.0 calls a request without an `id` a notification; `null` is still an id.
    let notification = id.is_none();
    if !envelope {
        // A notification is not answered at all; an id-bearing request must be told.
        return if notification {
            StatusCode::ACCEPTED.into_response()
        } else {
            let id = id.unwrap_or(Value::Null);
            Json(rpc_error(&id, -32600, "the request is not JSON-RPC 2.0")).into_response()
        };
    }
    let Some(id) = id else {
        // A notification has nothing to answer.
        return StatusCode::ACCEPTED.into_response();
    };
    let Some(method) = method else {
        return Json(rpc_error(&id, -32600, "the request has no method")).into_response();
    };
    match protocol::dispatch(&state, &token, method, &params).await {
        Ok(result) => Json(rpc_result(&id, &result)).into_response(),
        Err(fault) => Json(rpc_error(&id, fault.code, &fault.message)).into_response(),
    }
}

/// Whether the request's `Origin`, when it has one, is this installation's.
/// A command-line client sends none, and that passes.
fn origin_allowed(state: &AppState, headers: &HeaderMap) -> bool {
    match headers
        .get(axum::http::header::ORIGIN)
        .and_then(|value| value.to_str().ok())
    {
        Some(candidate) => state.origin.accepts(candidate),
        None => true,
    }
}

/// The live token behind the request's `Authorization: Bearer` header; a database
/// failure is an error, not an unknown token.
async fn live_token(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<Option<store::Token>, ApiError> {
    let Some(header) = headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
    else {
        return Ok(None);
    };
    let Some((scheme, token)) = header.split_once(' ') else {
        return Ok(None);
    };
    if !scheme.eq_ignore_ascii_case("bearer") {
        return Ok(None);
    }
    let hash = hash_token(token.trim());
    Ok(store::live(&state.pool, &hash).await?)
}

/// 401 with the scheme a client must retry with.
fn unauthorized() -> Response {
    let mut response = ApiError::unauthenticated().into_response();
    response
        .headers_mut()
        .insert(WWW_AUTHENTICATE, "Bearer".parse().expect("a header value"));
    response
}
