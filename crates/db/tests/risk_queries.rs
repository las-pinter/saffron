//! The risk threshold store: its round trip, its per-figure default, and a
//! stored row that does not read taking the read down rather than silently
//! reverting to the default.

use saffron_core::risk::{Figure, Thresholds};
use saffron_db::{
    open_in_memory,
    portfolios::{self, NewPortfolio},
    risk,
    users::{self, NewUser},
};
use sqlx::SqlitePool;

fn now() -> jiff::Timestamp {
    "2026-12-12T12:00:00Z".parse().expect("timestamp")
}

async fn db() -> SqlitePool {
    open_in_memory().await.expect("in-memory database")
}

/// A portfolio owned by a fresh user.
async fn portfolio(pool: &SqlitePool, name: &str) -> i64 {
    let user = users::create(
        pool,
        NewUser {
            username: name,
            display_name: name,
            is_admin: false,
            password_hash: Some("$argon2id$placeholder"),
        },
        now(),
    )
    .await
    .expect("a user");
    portfolios::create(
        pool,
        NewPortfolio {
            owner_id: user,
            name,
            base_currency: "EUR",
        },
        now(),
    )
    .await
    .expect("a portfolio")
}

fn lines(amber: i64, red: i64) -> Thresholds {
    Thresholds {
        amber: amber.into(),
        red: red.into(),
    }
}

#[tokio::test]
async fn a_stored_line_reads_back_and_each_figure_keeps_its_own() {
    let pool = db().await;
    let id = portfolio(&pool, "Home").await;

    risk::store(
        &pool,
        id,
        &[
            (Figure::LargestHolding, lines(25, 35)),
            (Figure::Drawdown, lines(20, 45)),
        ],
    )
    .await
    .expect("the lines");
    // A second store of one figure leaves the other alone.
    risk::store(&pool, id, &[(Figure::LargestHolding, lines(22, 33))])
        .await
        .expect("the line");

    let stored = risk::thresholds(&pool, id).await.expect("the lines");
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[&Figure::LargestHolding], lines(22, 33));
    assert_eq!(stored[&Figure::Drawdown], lines(20, 45));
    // A figure never stored has no row and reads its default.
    assert!(!stored.contains_key(&Figure::Volatility));
}

#[tokio::test]
async fn a_stored_row_that_does_not_read_is_an_error() {
    let pool = db().await;
    let id = portfolio(&pool, "Home").await;

    // A figure the code does not know must not be skipped, or its line would
    // silently read as the default.
    risk::store(&pool, id, &[(Figure::Volatility, lines(18, 25))])
        .await
        .expect("the line");
    sqlx::query("UPDATE portfolio_risk_thresholds SET figure = 'nonsense' WHERE portfolio_id = ?")
        .bind(id)
        .execute(&pool)
        .await
        .expect("the row");
    assert!(errors(&pool, id).await, "an unknown figure must not read");

    // So must a line that is not a decimal.
    sqlx::query("UPDATE portfolio_risk_thresholds SET figure = 'volatility', amber = '1e3'")
        .execute(&pool)
        .await
        .expect("the row");
    assert!(errors(&pool, id).await, "a line that is not decimal");
}

/// Whether reading `id`'s lines fails.
async fn errors(pool: &SqlitePool, id: i64) -> bool {
    risk::thresholds(pool, id).await.is_err()
}
