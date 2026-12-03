//! The MCP token and call tables.

use saffron_db::{mcp, open_in_memory};
use sqlx::SqlitePool;

async fn db() -> SqlitePool {
    open_in_memory().await.expect("in-memory database")
}

async fn user(pool: &SqlitePool, name: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO users (username, display_name, created_at)
         VALUES (?, ?, '2026-12-01T12:00:00Z') RETURNING id",
    )
    .bind(name)
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("insert user")
}

const NOW: &str = "2026-12-01T12:00:00Z";

#[tokio::test]
async fn a_created_token_lists_and_is_found_by_its_hash() {
    let pool = db().await;
    let owner = user(&pool, "las").await;

    let stored = mcp::create(&pool, owner, "desk", "read", b"hash-one", NOW)
        .await
        .expect("create");
    let listed = mcp::tokens(&pool, owner).await.expect("list");
    let found = mcp::live(&pool, b"hash-one").await.expect("live");

    assert_eq!(stored.name, "desk");
    assert_eq!(listed, vec![stored.clone()]);
    assert_eq!(found, Some(stored));
    assert_eq!(mcp::live(&pool, b"other").await.expect("live"), None);
}

#[tokio::test]
async fn a_revoked_token_is_listed_nowhere_and_answers_nothing() {
    let pool = db().await;
    let owner = user(&pool, "las").await;
    let stored = mcp::create(&pool, owner, "desk", "read", b"hash-one", NOW)
        .await
        .expect("create");

    assert!(
        mcp::revoke(&pool, owner, stored.id, NOW)
            .await
            .expect("revoke")
    );

    assert_eq!(mcp::tokens(&pool, owner).await.expect("list"), []);
    assert_eq!(mcp::live(&pool, b"hash-one").await.expect("live"), None);
    // A second revoke finds nothing to change.
    assert!(
        !mcp::revoke(&pool, owner, stored.id, NOW)
            .await
            .expect("revoke")
    );
}

#[tokio::test]
async fn one_user_cannot_revoke_another_users_token() {
    let pool = db().await;
    let owner = user(&pool, "las").await;
    let other = user(&pool, "bob").await;
    let stored = mcp::create(&pool, owner, "desk", "read", b"hash-one", NOW)
        .await
        .expect("create");

    assert!(
        !mcp::revoke(&pool, other, stored.id, NOW)
            .await
            .expect("revoke")
    );
    assert_eq!(
        mcp::live(&pool, b"hash-one").await.expect("live"),
        Some(stored)
    );
}

#[tokio::test]
async fn a_call_is_logged_under_its_token_and_owner() {
    let pool = db().await;
    let owner = user(&pool, "las").await;
    let stored = mcp::create(&pool, owner, "desk", "read", b"hash-one", NOW)
        .await
        .expect("create");

    mcp::log_call(&pool, stored.id, owner, "holdings", "ok", NOW)
        .await
        .expect("log");
    mcp::log_call(&pool, stored.id, owner, "prices", "not_found", NOW)
        .await
        .expect("log");
    mcp::touch(&pool, stored.id, "2026-12-01T13:00:00Z")
        .await
        .expect("touch");

    let calls = mcp::recent_calls(&pool, owner, 10).await.expect("calls");
    assert_eq!(
        calls
            .iter()
            .map(|call| call.tool.as_str())
            .collect::<Vec<_>>(),
        vec!["prices", "holdings"]
    );
    assert_eq!(calls[0].outcome, "not_found");
    let listed = mcp::tokens(&pool, owner).await.expect("list");
    assert_eq!(
        listed[0].last_used_at,
        Some("2026-12-01T13:00:00Z".to_owned())
    );
}
