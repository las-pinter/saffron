//! The token screen: a signed-in user creates and revokes their own MCP tokens.

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{delete, get},
};
use saffron_db::{audit, mcp as store, time};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{
        extract::CurrentUser,
        token::{RandomError, hash_token, random_token},
    },
    error::{ApiError, ApiResult},
    request::{JsonBody, PathParam},
    state::AppState,
    tools::Scope,
    users::record_audit,
};

/// The token routes, mounted under `/api`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/mcp/tokens", get(list).post(create))
        .route("/mcp/tokens/{id}", delete(revoke))
}

/// One token as its owner sees it; the secret never leaves its creation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenView {
    /// Row id.
    pub id: i64,
    /// The name its owner gave it.
    pub name: String,
    /// `read` or `write`: what the token may call.
    pub scope: String,
    /// When it was created, as RFC 3339 UTC.
    pub created_at: String,
    /// When it last answered a call, as RFC 3339 UTC.
    pub last_used_at: Option<String>,
}

impl TokenView {
    fn of(token: store::Token) -> Self {
        Self {
            id: token.id,
            name: token.name,
            scope: token.scope,
            created_at: token.created_at,
            last_used_at: token.last_used_at,
        }
    }
}

/// A new token with its secret, shown once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreatedTokenView {
    /// The secret; only its hash is stored, so this is the one time it is readable.
    pub token: String,
    /// The rest of the row.
    #[serde(flatten)]
    pub view: TokenView,
}

/// Body of `POST /api/mcp/tokens`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewToken {
    name: String,
    /// `read` (the default) or `write`, the scope the token gets.
    #[serde(default)]
    scope: Option<String>,
}

/// `GET /api/mcp/tokens`: the caller's live tokens, newest first.
pub async fn list(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<TokenView>>> {
    let tokens = store::tokens(&state.pool, user.0.user.id).await?;
    Ok(Json(tokens.into_iter().map(TokenView::of).collect()))
}

/// `POST /api/mcp/tokens`: creates a token and answers its one readable copy.
pub async fn create(
    State(state): State<AppState>,
    user: CurrentUser,
    JsonBody(request): JsonBody<NewToken>,
) -> ApiResult<(StatusCode, Json<CreatedTokenView>)> {
    let name = request.name.trim();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(ApiError::bad_request(
            "invalid_name",
            "a token needs a name of 1 to 80 characters",
        ));
    }
    let scope = match request.scope.as_deref() {
        None => Scope::Read,
        Some(text) => Scope::parse(text)
            .ok_or_else(|| ApiError::bad_request("invalid_scope", "a token is read or write"))?,
    };
    let token = random_token().map_err(|error: RandomError| ApiError::internal(error))?;
    let hash = hash_token(&token);
    let stored = store::create(
        &state.pool,
        user.0.user.id,
        name,
        scope.as_str(),
        &hash,
        &time::to_text(state.clock.now()),
    )
    .await?;
    let detail = format!("scope {}", scope.as_str());
    let entry = audit::Entry {
        user_id: Some(user.0.user.id),
        action: "mcp.token.create",
        target: Some(name),
        detail: Some(&detail),
    };
    record_audit(&state, entry).await;
    Ok((
        StatusCode::CREATED,
        Json(CreatedTokenView {
            token,
            view: TokenView::of(stored),
        }),
    ))
}

/// `DELETE /api/mcp/tokens/{id}`: revokes one of the caller's tokens.
pub async fn revoke(
    State(state): State<AppState>,
    user: CurrentUser,
    PathParam(token_id): PathParam<i64>,
) -> ApiResult<StatusCode> {
    if !store::revoke(
        &state.pool,
        user.0.user.id,
        token_id,
        &time::to_text(state.clock.now()),
    )
    .await?
    {
        return Err(ApiError::not_found());
    }
    let detail = format!("token {token_id}");
    let entry = audit::Entry {
        user_id: Some(user.0.user.id),
        action: "mcp.token.revoke",
        target: None,
        detail: Some(&detail),
    };
    record_audit(&state, entry).await;
    Ok(StatusCode::NO_CONTENT)
}
