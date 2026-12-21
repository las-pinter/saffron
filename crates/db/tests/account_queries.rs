//! Accounts: whether their cash counts in the portfolio's value.

use jiff::Timestamp;
use saffron_core::book::AccountKind;
use saffron_db::{accounts, open_in_memory};
use sqlx::SqlitePool;

const NOW: &str = "2026-12-20T12:00:00Z";

async fn db() -> SqlitePool {
    open_in_memory().await.expect("in-memory database")
}

async fn portfolio(pool: &SqlitePool) -> i64 {
    let owner: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, display_name, created_at) VALUES ('owner', 'Owner', ?)
         RETURNING id",
    )
    .bind(NOW)
    .fetch_one(pool)
    .await
    .expect("insert user");
    sqlx::query_scalar(
        "INSERT INTO portfolios (owner_id, name, base_currency, created_at)
         VALUES (?, 'Main', 'EUR', ?) RETURNING id",
    )
    .bind(owner)
    .bind(NOW)
    .fetch_one(pool)
    .await
    .expect("insert portfolio")
}

/// An account stored the way rows were written before the column existed.
async fn stored_account(pool: &SqlitePool, portfolio_id: i64) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO accounts (portfolio_id, name, kind, currency, created_at)
         VALUES (?, 'Broker', 'book_entry', 'EUR', ?) RETURNING id",
    )
    .bind(portfolio_id)
    .bind(NOW)
    .fetch_one(pool)
    .await
    .expect("insert account")
}

fn setting(tracks_cash: bool) -> accounts::AccountChanges<'static> {
    accounts::AccountChanges {
        name: None,
        tracks_cash: Some(tracks_cash),
    }
}

#[tokio::test]
async fn an_account_stored_without_the_setting_does_not_track_cash() {
    let pool = db().await;
    let portfolio_id = portfolio(&pool).await;
    let id = stored_account(&pool, portfolio_id).await;

    let account = accounts::get(&pool, portfolio_id, id)
        .await
        .expect("query")
        .expect("the account");

    assert!(!account.tracks_cash);
}

#[tokio::test]
async fn a_new_account_keeps_the_setting_it_was_created_with() {
    let pool = db().await;
    let portfolio_id = portfolio(&pool).await;
    let new = accounts::NewAccount {
        portfolio_id,
        name: "Broker",
        kind: AccountKind::BookEntry,
        currency: "EUR",
        institution: None,
        tracks_cash: true,
    };

    let id = accounts::create(&pool, new, Timestamp::UNIX_EPOCH)
        .await
        .expect("create");

    let listed = accounts::list(&pool, portfolio_id).await.expect("list");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, id);
    assert!(listed[0].tracks_cash);
}

#[tokio::test]
async fn the_setting_can_be_turned_on_and_off() {
    let pool = db().await;
    let portfolio_id = portfolio(&pool).await;
    let id = stored_account(&pool, portfolio_id).await;

    let on = accounts::update(&pool, portfolio_id, id, setting(true))
        .await
        .expect("turn on");
    let after_on = accounts::get(&pool, portfolio_id, id)
        .await
        .expect("query")
        .expect("the account");
    let off = accounts::update(&pool, portfolio_id, id, setting(false))
        .await
        .expect("turn off");
    let after_off = accounts::get(&pool, portfolio_id, id)
        .await
        .expect("query")
        .expect("the account");

    assert!(on && off);
    assert!(after_on.tracks_cash);
    assert!(!after_off.tracks_cash);
}

#[tokio::test]
async fn the_setting_of_another_portfolios_account_is_not_changed() {
    let pool = db().await;
    let portfolio_id = portfolio(&pool).await;
    let id = stored_account(&pool, portfolio_id).await;

    let changed = accounts::update(&pool, portfolio_id + 1, id, setting(true))
        .await
        .expect("query");

    assert!(!changed);
}

#[tokio::test]
async fn a_name_and_the_setting_change_together() {
    let pool = db().await;
    let portfolio_id = portfolio(&pool).await;
    let id = stored_account(&pool, portfolio_id).await;
    let changes = accounts::AccountChanges {
        name: Some("Nordnet"),
        tracks_cash: Some(true),
    };

    accounts::update(&pool, portfolio_id, id, changes)
        .await
        .expect("update");

    let account = accounts::get(&pool, portfolio_id, id)
        .await
        .expect("query")
        .expect("the account");
    assert_eq!(account.name, "Nordnet");
    assert!(account.tracks_cash);
}

#[tokio::test]
async fn a_taken_name_leaves_the_setting_unchanged() {
    let pool = db().await;
    let portfolio_id = portfolio(&pool).await;
    let id = stored_account(&pool, portfolio_id).await;
    sqlx::query(
        "INSERT INTO accounts (portfolio_id, name, kind, currency, created_at)
         VALUES (?, 'Taken', 'book_entry', 'EUR', ?)",
    )
    .bind(portfolio_id)
    .bind(NOW)
    .execute(&pool)
    .await
    .expect("insert the other account");
    let changes = accounts::AccountChanges {
        name: Some("Taken"),
        tracks_cash: Some(true),
    };

    let result = accounts::update(&pool, portfolio_id, id, changes).await;

    assert!(result.is_err_and(|error| saffron_db::is_unique_violation(&error)));
    let account = accounts::get(&pool, portfolio_id, id)
        .await
        .expect("query")
        .expect("the account");
    assert_eq!(account.name, "Broker");
    assert!(!account.tracks_cash, "the failed update changed nothing");
}

#[tokio::test]
async fn the_setting_is_only_zero_or_one() {
    let pool = db().await;
    let portfolio_id = portfolio(&pool).await;
    let id = stored_account(&pool, portfolio_id).await;

    let result = sqlx::query("UPDATE accounts SET tracks_cash = 2 WHERE id = ?")
        .bind(id)
        .execute(&pool)
        .await;

    assert!(result.is_err(), "the CHECK must refuse 2");
}
