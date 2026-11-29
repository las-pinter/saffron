//! News readings: one per item and portfolio, and the items still unread.

use saffron_db::{
    news::{self, NewItem},
    news_analysis::{self, Analysis, Confidence, Sentiment},
    open_in_memory,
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

async fn portfolio(pool: &SqlitePool, owner: i64, name: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO portfolios (owner_id, name, base_currency, created_at)
         VALUES (?, ?, 'EUR', '2026-11-29T12:00:00Z') RETURNING id",
    )
    .bind(owner)
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("insert portfolio")
}

async fn instrument(pool: &SqlitePool, name: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO instruments (kind, name, currency, created_at)
         VALUES ('stock', ?, 'EUR', '2026-11-29T12:00:00Z') RETURNING id",
    )
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("insert instrument")
}

async fn item(pool: &SqlitePool, title: &str, day: &str) -> i64 {
    let item = NewItem {
        source: "nasdaq".to_owned(),
        source_id: None,
        url: "https://example.test/story".to_owned(),
        title: title.to_owned(),
        summary: None,
        category: None,
        publisher: None,
        published_at: format!("{day}T09:00:00Z"),
        published_day: day.to_owned(),
    };
    news::store(pool, &item, "2026-11-29T12:00:00Z")
        .await
        .expect("store the item")
        .0
}

fn reading(news_id: i64, portfolio_id: i64, impact: i64) -> Analysis {
    Analysis {
        news_id,
        portfolio_id,
        model: "claude-sonnet-5-5".to_owned(),
        summary: "The order lifts the outlook.".to_owned(),
        sentiment: Sentiment::Positive,
        impact,
        confidence: Confidence::High,
        created_at: "2026-11-29T12:00:00Z".to_owned(),
    }
}

#[tokio::test]
async fn a_reading_is_stored_once_per_item_and_portfolio() {
    let pool = db().await;
    let owner = user(&pool, "owner").await;
    let home = portfolio(&pool, owner, "Home").await;
    let news_id = item(&pool, "Nokia wins the order", "2026-11-28").await;

    news_analysis::record(&pool, &reading(news_id, home, 3))
        .await
        .expect("first");
    news_analysis::record(&pool, &reading(news_id, home, 5))
        .await
        .expect("second");

    let readings = news_analysis::analyses(&pool, home, &[news_id])
        .await
        .expect("readings");
    assert_eq!(readings.len(), 1);
    assert_eq!(readings[0].impact, 3);
}

#[tokio::test]
async fn an_item_read_for_one_portfolio_is_unread_for_another() {
    let pool = db().await;
    let owner = user(&pool, "owner").await;
    let home = portfolio(&pool, owner, "Home").await;
    let work = portfolio(&pool, owner, "Work").await;
    let held = instrument(&pool, "Nokia").await;
    let news_id = item(&pool, "Nokia wins the order", "2026-11-28").await;
    news::link(&pool, news_id, held).await.expect("link");
    news_analysis::record(&pool, &reading(news_id, home, 4))
        .await
        .expect("reading");

    let pending = news::unanalyzed(&pool, work, &[held], 20, "2026-11-29T00:00:00Z")
        .await
        .expect("pending");
    assert_eq!(pending.len(), 1);

    let pending = news::unanalyzed(&pool, home, &[held], 20, "2026-11-29T00:00:00Z")
        .await
        .expect("pending");
    assert_eq!(pending.len(), 0);
}

#[tokio::test]
async fn the_newest_unread_items_come_first_and_the_batch_is_capped() {
    let pool = db().await;
    let owner = user(&pool, "owner").await;
    let home = portfolio(&pool, owner, "Home").await;
    let held = instrument(&pool, "Nokia").await;
    for (title, day) in [
        ("Old news", "2026-11-26"),
        ("Newest news", "2026-11-28"),
        ("Middle news", "2026-11-27"),
    ] {
        let id = item(&pool, title, day).await;
        news::link(&pool, id, held).await.expect("link");
    }

    let pending = news::unanalyzed(&pool, home, &[held], 2, "2026-11-29T00:00:00Z")
        .await
        .expect("pending");

    let titles: Vec<&str> = pending
        .iter()
        .map(|(item, _)| item.title.as_str())
        .collect();
    assert_eq!(titles, ["Newest news", "Middle news"]);
}

#[tokio::test]
async fn an_unreadable_reading_fails_the_read() {
    let pool = db().await;
    let owner = user(&pool, "owner").await;
    let home = portfolio(&pool, owner, "Home").await;
    let news_id = item(&pool, "Nokia wins the order", "2026-11-28").await;
    news_analysis::record(&pool, &reading(news_id, home, 3))
        .await
        .expect("reading");
    // The CHECK constraint keeps bad values out, so the corruption takes the
    // pragma that turns it off for this connection.
    let mut connection = pool.acquire().await.expect("a connection");
    sqlx::query("PRAGMA ignore_check_constraints = ON")
        .execute(&mut *connection)
        .await
        .expect("turn the checks off");
    sqlx::query("UPDATE news_analysis SET sentiment = 'odd'")
        .execute(&mut *connection)
        .await
        .expect("corrupt the row");
    // The in-memory database has one connection; the read needs it back.
    drop(connection);

    let failed = news_analysis::analyses(&pool, home, &[news_id]).await;

    assert!(failed.is_err(), "{failed:?}");
}

#[tokio::test]
async fn an_out_of_range_impact_is_refused_by_the_database() {
    let pool = db().await;
    let owner = user(&pool, "owner").await;
    let home = portfolio(&pool, owner, "Home").await;
    let news_id = item(&pool, "Nokia wins the order", "2026-11-28").await;

    for impact in [0, 6] {
        let stored = news_analysis::record(&pool, &reading(news_id, home, impact)).await;

        assert!(stored.is_err(), "{impact}: {stored:?}");
    }
}
