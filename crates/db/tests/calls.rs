//! Stored AI calls: the round trip, the one-per-day slot, and the cascade.

use saffron_db::{
    calls::{self, Direction, NewCall},
    news_analysis::Confidence,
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
    .bind("2026-11-30T12:00:00Z")
    .fetch_one(pool)
    .await
    .expect("insert user")
}

async fn portfolio(pool: &SqlitePool, owner: i64, name: &str) -> i64 {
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

async fn instrument(pool: &SqlitePool, name: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO instruments (kind, name, currency, created_at)
         VALUES ('stock', ?, 'EUR', '2026-11-30T12:00:00Z') RETURNING id",
    )
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("insert instrument")
}

fn call(portfolio_id: i64, instrument_id: i64, benchmark_instrument_id: i64, day: &str) -> NewCall {
    NewCall {
        portfolio_id,
        instrument_id,
        user_id: None,
        direction: Direction::Buy,
        confidence: Confidence::High,
        reasons: vec!["The order lifts the outlook.".to_owned()],
        invalidation: "Margins fall".to_owned(),
        data_used: vec!["prices".to_owned(), "news".to_owned()],
        price: "60".to_owned(),
        price_date: "2026-11-28".to_owned(),
        currency: "EUR".to_owned(),
        benchmark_instrument_id,
        benchmark_price: "100".to_owned(),
        benchmark_price_date: "2026-11-28".to_owned(),
        benchmark_currency: "EUR".to_owned(),
        called_at: "2026-11-30T09:00:00Z".to_owned(),
        called_on: day.to_owned(),
        model: "claude-sonnet-5-5".to_owned(),
    }
}

#[tokio::test]
async fn a_call_round_trips_with_its_strings() {
    let pool = db().await;
    let owner = user(&pool, "ana").await;
    let id = portfolio(&pool, owner, "Home").await;
    let nokia = instrument(&pool, "Nokia").await;
    let world = instrument(&pool, "World").await;

    let stored = calls::insert(&pool, &call(id, nokia, world, "2026-11-30"))
        .await
        .expect("insert")
        .expect("the first call");

    assert_eq!(stored.direction, Direction::Buy);
    assert_eq!(stored.confidence, Confidence::High);
    assert_eq!(stored.instrument_name, "Nokia");
    assert_eq!(stored.benchmark_name, "World");
    assert_eq!(stored.reasons, ["The order lifts the outlook."]);
    assert_eq!(stored.data_used, ["prices", "news"]);
    assert_eq!(stored.price, "60");
    let listed = calls::for_portfolio(&pool, id, 10).await.expect("list");
    assert_eq!(listed, [stored]);
}

#[tokio::test]
async fn a_second_call_on_the_same_day_is_dropped() {
    let pool = db().await;
    let owner = user(&pool, "ana").await;
    let id = portfolio(&pool, owner, "Home").await;
    let nokia = instrument(&pool, "Nokia").await;
    let world = instrument(&pool, "World").await;

    calls::insert(&pool, &call(id, nokia, world, "2026-11-30"))
        .await
        .expect("insert")
        .expect("the first call");
    let second = calls::insert(&pool, &call(id, nokia, world, "2026-11-30"))
        .await
        .expect("insert");

    assert_eq!(second, None);
}

#[tokio::test]
async fn the_same_day_is_per_instrument() {
    let pool = db().await;
    let owner = user(&pool, "ana").await;
    let id = portfolio(&pool, owner, "Home").await;
    let nokia = instrument(&pool, "Nokia").await;
    let other = instrument(&pool, "Kone").await;
    let world = instrument(&pool, "World").await;

    calls::insert(&pool, &call(id, nokia, world, "2026-11-30"))
        .await
        .expect("insert")
        .expect("the Nokia call");
    let second = calls::insert(&pool, &call(id, other, world, "2026-11-30"))
        .await
        .expect("insert");

    assert!(second.is_some());
}

#[tokio::test]
async fn a_call_on_the_next_day_is_stored() {
    let pool = db().await;
    let owner = user(&pool, "ana").await;
    let id = portfolio(&pool, owner, "Home").await;
    let nokia = instrument(&pool, "Nokia").await;
    let world = instrument(&pool, "World").await;

    calls::insert(&pool, &call(id, nokia, world, "2026-11-30"))
        .await
        .expect("insert");
    let next = calls::insert(&pool, &call(id, nokia, world, "2026-12-01"))
        .await
        .expect("insert");

    assert!(next.is_some());
}

#[tokio::test]
async fn an_instrument_with_calls_cannot_be_deleted() {
    let pool = db().await;
    let owner = user(&pool, "ana").await;
    let id = portfolio(&pool, owner, "Home").await;
    let nokia = instrument(&pool, "Nokia").await;
    let world = instrument(&pool, "World").await;
    calls::insert(&pool, &call(id, nokia, world, "2026-11-30"))
        .await
        .expect("insert")
        .expect("the call");

    let result = sqlx::query("DELETE FROM instruments WHERE id = ?")
        .bind(nokia)
        .execute(&pool)
        .await;

    assert!(result.is_err(), "the track record keeps its instrument");
    assert_eq!(
        calls::for_portfolio(&pool, id, 10)
            .await
            .expect("list")
            .len(),
        1
    );
}

#[tokio::test]
async fn an_unreadable_reasons_list_fails_the_read() {
    let pool = db().await;
    let owner = user(&pool, "ana").await;
    let id = portfolio(&pool, owner, "Home").await;
    let nokia = instrument(&pool, "Nokia").await;
    let world = instrument(&pool, "World").await;
    let stored = calls::insert(&pool, &call(id, nokia, world, "2026-11-30"))
        .await
        .expect("insert")
        .expect("the call");
    sqlx::query("UPDATE calls SET reasons = 'not-json' WHERE id = ?")
        .bind(stored.id)
        .execute(&pool)
        .await
        .expect("corrupt the reasons");

    let error = calls::for_portfolio(&pool, id, 10)
        .await
        .expect_err("an unreadable list");

    assert!(matches!(error, sqlx::Error::Protocol(_)), "{error:?}");
}
