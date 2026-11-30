//! Stored digests: one per portfolio and local day, replaced on a rerun.

use saffron_db::{
    digests::{self, Digest},
    open_in_memory,
};
use sqlx::SqlitePool;

async fn db() -> SqlitePool {
    open_in_memory().await.expect("in-memory database")
}

async fn portfolio(pool: &SqlitePool, name: &str) -> i64 {
    let owner: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, display_name, created_at)
         VALUES (?, ?, '2026-11-30T12:00:00Z') RETURNING id",
    )
    .bind(name)
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("insert user");
    sqlx::query_scalar(
        "INSERT INTO portfolios (owner_id, name, base_currency, created_at)
         VALUES (?, ?, 'EUR', '2026-11-30T12:00:00Z') RETURNING id",
    )
    .bind(owner)
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("insert portfolio")
}

fn digest(portfolio_id: i64, day: &str, text: &str) -> Digest {
    Digest {
        id: 0,
        portfolio_id,
        day: day.to_owned(),
        text: text.to_owned(),
        model: "claude-sonnet-5-5".to_owned(),
        created_at: "2026-11-30T07:00:00Z".to_owned(),
    }
}

#[tokio::test]
async fn a_digest_round_trips() {
    let pool = db().await;
    let id = portfolio(&pool, "Home").await;

    let stored = digests::store(&pool, &digest(id, "2026-11-30", "Calm morning."))
        .await
        .expect("store");

    assert!(stored.id > 0);
    assert_eq!(
        digests::latest(&pool, id).await.expect("latest"),
        Some(stored)
    );
}

#[tokio::test]
async fn a_rerun_replaces_the_days_digest() {
    let pool = db().await;
    let id = portfolio(&pool, "Home").await;
    digests::store(&pool, &digest(id, "2026-11-30", "First."))
        .await
        .expect("store");

    let second = digests::store(&pool, &digest(id, "2026-11-30", "Second."))
        .await
        .expect("store");

    assert_eq!(second.text, "Second.");
    assert_eq!(
        digests::history(&pool, id, 10)
            .await
            .expect("history")
            .len(),
        1
    );
}

#[tokio::test]
async fn the_history_is_newest_first() {
    let pool = db().await;
    let id = portfolio(&pool, "Home").await;
    for day in ["2026-11-28", "2026-11-30", "2026-11-29"] {
        digests::store(&pool, &digest(id, day, "Brief."))
            .await
            .expect("store");
    }

    let days: Vec<String> = digests::history(&pool, id, 10)
        .await
        .expect("history")
        .into_iter()
        .map(|digest| digest.day)
        .collect();

    assert_eq!(days, ["2026-11-30", "2026-11-29", "2026-11-28"]);
}

#[tokio::test]
async fn a_digest_belongs_to_its_portfolio() {
    let pool = db().await;
    let home = portfolio(&pool, "Home").await;
    let other = portfolio(&pool, "Other").await;
    digests::store(&pool, &digest(home, "2026-11-30", "Home brief."))
        .await
        .expect("store");

    assert!(
        digests::latest(&pool, other)
            .await
            .expect("latest")
            .is_none()
    );
}

#[tokio::test]
async fn deleting_the_portfolio_removes_its_digests() {
    let pool = db().await;
    let id = portfolio(&pool, "Home").await;
    digests::store(&pool, &digest(id, "2026-11-30", "Brief."))
        .await
        .expect("store");

    sqlx::query("DELETE FROM portfolios WHERE id = ?")
        .bind(id)
        .execute(&pool)
        .await
        .expect("delete the portfolio");

    assert!(digests::latest(&pool, id).await.expect("latest").is_none());
}
