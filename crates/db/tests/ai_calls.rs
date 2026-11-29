//! The AI call log, the month's spend, and the per-user settings.

use rust_decimal::Decimal;
use saffron_db::{
    ai_calls::{self, Entry, Status},
    open_in_memory, user_settings,
};
use sqlx::SqlitePool;

async fn db() -> SqlitePool {
    open_in_memory().await.expect("in-memory database")
}

async fn user(pool: &SqlitePool, username: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO users (username, display_name, created_at) VALUES (?, ?, ?) RETURNING id",
    )
    .bind(username)
    .bind(username)
    .bind("2026-11-29T12:00:00Z")
    .fetch_one(pool)
    .await
    .expect("insert user")
}

fn entry<'a>(at: &'a str, cost: &'a str, status: Status) -> Entry<'a> {
    Entry {
        at,
        user_id: None,
        provider: "anthropic",
        model: "claude-sonnet-5-5",
        purpose: "digest",
        input_tokens: 1_000,
        output_tokens: 500,
        cost_eur: cost.parse().expect("decimal"),
        duration_ms: 900,
        status,
        error_code: None,
        price_known: true,
    }
}

#[tokio::test]
async fn a_call_is_stored_with_its_cost() {
    let pool = db().await;

    ai_calls::record(
        &pool,
        &entry("2026-11-29T09:00:00Z", "0.009625", Status::Ok),
    )
    .await
    .expect("record");

    let spent = ai_calls::spent_since(&pool, "2026-11-01T00:00:00Z")
        .await
        .expect("spend");
    assert_eq!(spent, Decimal::new(9625, 6));
}

#[tokio::test]
async fn the_spend_counts_only_calls_since_the_start() {
    let pool = db().await;
    ai_calls::record(&pool, &entry("2026-10-30T09:00:00Z", "5", Status::Ok))
        .await
        .expect("old");
    ai_calls::record(&pool, &entry("2026-11-02T09:00:00Z", "1.5", Status::Ok))
        .await
        .expect("new");

    let spent = ai_calls::spent_since(&pool, "2026-11-01T00:00:00Z")
        .await
        .expect("spend");

    assert_eq!(spent, Decimal::new(15, 1));
}

#[tokio::test]
async fn a_refused_call_lists_with_its_code() {
    let pool = db().await;
    let owner = user(&pool, "owner").await;
    let mut refused = entry("2026-11-29T09:00:00Z", "0", Status::Refused);
    refused.user_id = Some(owner);
    refused.error_code = Some("ai_cap_reached");
    ai_calls::record(&pool, &refused).await.expect("record");

    let calls = ai_calls::recent(&pool, owner, 10).await.expect("read");

    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].status, "refused");
    assert_eq!(calls[0].error_code.as_deref(), Some("ai_cap_reached"));
}

#[tokio::test]
async fn the_read_lists_the_newest_calls_first() {
    let pool = db().await;
    let owner = user(&pool, "owner").await;
    for at in ["2026-11-28T09:00:00Z", "2026-11-29T09:00:00Z"] {
        let mut call = entry(at, "0", Status::Ok);
        call.user_id = Some(owner);
        ai_calls::record(&pool, &call).await.expect("record");
    }

    let calls = ai_calls::recent(&pool, owner, 10).await.expect("read");

    assert_eq!(calls[0].at, "2026-11-29T09:00:00Z");
}

#[tokio::test]
async fn pruning_takes_the_old_calls() {
    let pool = db().await;
    ai_calls::record(&pool, &entry("2025-01-01T09:00:00Z", "5", Status::Ok))
        .await
        .expect("old");
    ai_calls::record(&pool, &entry("2026-11-29T09:00:00Z", "1", Status::Ok))
        .await
        .expect("new");

    let gone = ai_calls::prune(&pool, "2026-01-01T00:00:00Z")
        .await
        .expect("prune");

    assert_eq!(gone, 1);
    let spent = ai_calls::spent_since(&pool, "2025-01-01T00:00:00Z")
        .await
        .expect("spend");
    assert_eq!(spent, Decimal::ONE, "the newer call is the one kept");
}

#[tokio::test]
async fn a_user_setting_round_trips_and_removes() {
    let pool = db().await;
    let owner = user(&pool, "owner").await;

    user_settings::set(&pool, owner, "ai.privacy", "on")
        .await
        .expect("set");
    assert_eq!(
        user_settings::get(&pool, owner, "ai.privacy")
            .await
            .expect("get")
            .as_deref(),
        Some("on")
    );

    user_settings::set(&pool, owner, "ai.privacy", "off")
        .await
        .expect("replace");
    assert_eq!(
        user_settings::get(&pool, owner, "ai.privacy")
            .await
            .expect("get")
            .as_deref(),
        Some("off")
    );

    user_settings::remove(&pool, owner, "ai.privacy")
        .await
        .expect("remove");
    assert_eq!(
        user_settings::get(&pool, owner, "ai.privacy")
            .await
            .expect("get"),
        None
    );
}

#[tokio::test]
async fn an_unreadable_cost_fails_the_reads() {
    let pool = db().await;
    let owner = user(&pool, "owner").await;
    sqlx::query(
        "INSERT INTO ai_calls
            (at, user_id, provider, model, purpose, input_tokens, output_tokens, cost_eur,
             duration_ms, status, error_code, price_known)
         VALUES ('2026-11-29T09:00:00Z', ?, 'openai', 'gpt-4.1', 'ask', 1, 1, 'nope',
                 1, 'ok', NULL, 1)",
    )
    .bind(owner)
    .execute(&pool)
    .await
    .expect("the broken row");

    assert!(
        ai_calls::spent_since(&pool, "2026-11-01T00:00:00Z")
            .await
            .is_err(),
        "a broken cost must not count as zero"
    );
    assert!(ai_calls::recent(&pool, owner, 10).await.is_err());
}
