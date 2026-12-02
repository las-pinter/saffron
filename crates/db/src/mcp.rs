//! MCP bearer tokens and the log of the tool calls they made.

use sqlx::SqlitePool;

/// One bearer token, as its owner sees it; the secret itself is never stored.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Token {
    /// Row id.
    pub id: i64,
    /// The user the token acts for.
    pub user_id: i64,
    /// The name its owner gave it.
    pub name: String,
    /// `read` or `write`: what the token may call.
    pub scope: String,
    /// When it was created, as RFC 3339 text.
    pub created_at: String,
    /// When it last answered a call, as RFC 3339 text.
    pub last_used_at: Option<String>,
    /// When it was revoked, as RFC 3339 text; a revoked token no longer answers.
    pub revoked_at: Option<String>,
}

/// A static `SELECT` of every [`Token`] column, followed by `$tail`.
macro_rules! select_tokens {
    ($tail:literal) => {
        concat!(
            "SELECT id, user_id, name, scope, created_at, last_used_at, revoked_at
             FROM mcp_tokens ",
            $tail
        )
    };
}

/// Stores a new token for `user_id` and answers its row.
pub async fn create(
    pool: &SqlitePool,
    user_id: i64,
    name: &str,
    scope: &str,
    token_hash: &[u8],
    now: &str,
) -> Result<Token, sqlx::Error> {
    sqlx::query_as::<_, Token>(
        "INSERT INTO mcp_tokens (user_id, name, scope, token_hash, created_at)
         VALUES (?, ?, ?, ?, ?)
         RETURNING id, user_id, name, scope, created_at, last_used_at, revoked_at",
    )
    .bind(user_id)
    .bind(name)
    .bind(scope)
    .bind(token_hash)
    .bind(now)
    .fetch_one(pool)
    .await
}

/// Every live token of `user_id`, newest first.
pub async fn tokens(pool: &SqlitePool, user_id: i64) -> Result<Vec<Token>, sqlx::Error> {
    sqlx::query_as(select_tokens!(
        "WHERE user_id = ? AND revoked_at IS NULL ORDER BY id DESC"
    ))
    .bind(user_id)
    .fetch_all(pool)
    .await
}

/// Revokes one token of `user_id`; `false` when it is not that user's or is gone.
pub async fn revoke(
    pool: &SqlitePool,
    user_id: i64,
    token_id: i64,
    now: &str,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE mcp_tokens SET revoked_at = ?
         WHERE id = ? AND user_id = ? AND revoked_at IS NULL",
    )
    .bind(now)
    .bind(token_id)
    .bind(user_id)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// The live token whose secret hashes to `token_hash`; a revoked token and a
/// disabled owner's token answer nothing.
pub async fn live(pool: &SqlitePool, token_hash: &[u8]) -> Result<Option<Token>, sqlx::Error> {
    sqlx::query_as(
        "SELECT t.id, t.user_id, t.name, t.scope, t.created_at, t.last_used_at, t.revoked_at
         FROM mcp_tokens t JOIN users u ON u.id = t.user_id
         WHERE t.token_hash = ? AND t.revoked_at IS NULL AND u.disabled_at IS NULL",
    )
    .bind(token_hash)
    .fetch_optional(pool)
    .await
}

/// Records that a token answered a call.
pub async fn touch(pool: &SqlitePool, token_id: i64, now: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE mcp_tokens SET last_used_at = ? WHERE id = ?")
        .bind(now)
        .bind(token_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// One logged tool call.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct LoggedCall {
    /// The tool's name.
    pub tool: String,
    /// `ok`, or the failure's code.
    pub outcome: String,
    /// When the call arrived, as RFC 3339 text.
    pub called_at: String,
}

/// Logs one tool call; a failure is logged with its code.
pub async fn log_call(
    pool: &SqlitePool,
    token_id: i64,
    user_id: i64,
    tool: &str,
    outcome: &str,
    now: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO mcp_calls (token_id, user_id, tool, outcome, called_at)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(token_id)
    .bind(user_id)
    .bind(tool)
    .bind(outcome)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// The newest calls of `user_id`, newest first.
pub async fn recent_calls(
    pool: &SqlitePool,
    user_id: i64,
    limit: i64,
) -> Result<Vec<LoggedCall>, sqlx::Error> {
    sqlx::query_as(
        "SELECT tool, outcome, called_at FROM mcp_calls
         WHERE user_id = ? ORDER BY id DESC LIMIT ?",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(pool)
    .await
}
