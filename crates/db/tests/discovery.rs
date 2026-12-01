//! The discovery tables: the universe, watchlists, scans, and AI notes.

use saffron_db::{
    discovery::{self, Scan},
    open_in_memory,
};
use sqlx::SqlitePool;

async fn db() -> SqlitePool {
    open_in_memory().await.expect("in-memory database")
}

async fn instrument(pool: &SqlitePool, name: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO instruments (kind, name, currency, created_at)
         VALUES ('etf', ?, 'EUR', '2026-11-30T12:00:00Z') RETURNING id",
    )
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("insert instrument")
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

fn scan(day: &str, value: &str) -> Scan {
    Scan {
        day: day.to_owned(),
        return_6m: value.to_owned(),
        drawdown: "8.5".to_owned(),
        as_of: day.to_owned(),
        checked_at: "2026-11-30T08:00:00Z".to_owned(),
    }
}

#[tokio::test]
async fn an_added_instrument_keeps_the_universe_once() {
    let pool = db().await;
    let id = instrument(&pool, "iShares Core MSCI World").await;

    assert!(
        discovery::universe_add(&pool, id, Some("0.20"), "2026-11-30T08:00:00Z")
            .await
            .expect("add")
    );
    assert!(
        !discovery::universe_add(&pool, id, Some("0.50"), "2026-11-30T09:00:00Z")
            .await
            .expect("second add")
    );

    let universe = discovery::universe(&pool).await.expect("universe");
    assert_eq!(universe.len(), 1);
    assert_eq!(universe[0].fee_percent.as_deref(), Some("0.20"));
}

#[tokio::test]
async fn a_scan_round_trips_and_replaces_the_day() {
    let pool = db().await;
    let id = instrument(&pool, "iShares Core MSCI World").await;
    discovery::universe_add(&pool, id, None, "2026-11-30T08:00:00Z")
        .await
        .expect("add");

    discovery::record_scan(&pool, id, &scan("2026-11-30", "4.5"))
        .await
        .expect("record");
    discovery::record_scan(&pool, id, &scan("2026-12-01", "5.5"))
        .await
        .expect("replace");

    let universe = discovery::universe(&pool).await.expect("universe");
    let stored = universe[0].scan.as_ref().expect("a scan");
    assert_eq!(stored.day, "2026-12-01");
    assert_eq!(stored.return_6m, "5.5");
}

#[tokio::test]
async fn a_fee_can_be_set_and_cleared() {
    let pool = db().await;
    let id = instrument(&pool, "iShares Core MSCI World").await;
    discovery::universe_add(&pool, id, None, "2026-11-30T08:00:00Z")
        .await
        .expect("add");

    discovery::set_fee(&pool, id, Some("0.12"))
        .await
        .expect("set");
    assert_eq!(
        discovery::universe(&pool).await.expect("universe")[0]
            .fee_percent
            .as_deref(),
        Some("0.12")
    );
    discovery::set_fee(&pool, id, None).await.expect("clear");
    assert_eq!(
        discovery::universe(&pool).await.expect("universe")[0].fee_percent,
        None
    );
}

#[tokio::test]
async fn a_watchlist_belongs_to_its_portfolio() {
    let pool = db().await;
    let home = portfolio(&pool, "Home").await;
    let cabin = portfolio(&pool, "Cabin").await;
    let id = instrument(&pool, "iShares Core MSCI World").await;

    assert!(
        discovery::watchlist_add(&pool, home, id, "2026-11-30T08:00:00Z")
            .await
            .expect("add")
    );
    assert_eq!(discovery::watchlist(&pool, home).await.expect("list"), [id]);
    assert_eq!(
        discovery::watchlist(&pool, cabin).await.expect("list"),
        Vec::<i64>::new()
    );

    discovery::watchlist_remove(&pool, home, id)
        .await
        .expect("remove");
    assert_eq!(
        discovery::watchlist(&pool, home).await.expect("list"),
        Vec::<i64>::new()
    );
}

#[tokio::test]
async fn a_scan_covers_the_universe_and_the_watchlists() {
    let pool = db().await;
    let home = portfolio(&pool, "Home").await;
    let cabin = portfolio(&pool, "Cabin").await;
    let in_universe = instrument(&pool, "iShares Core MSCI World").await;
    let watched = instrument(&pool, "OP-Suomi Indeksi B").await;
    discovery::universe_add(&pool, in_universe, None, "2026-11-30T08:00:00Z")
        .await
        .expect("add");
    discovery::watchlist_add(&pool, home, watched, "2026-11-30T08:00:00Z")
        .await
        .expect("watch");
    discovery::watchlist_add(&pool, cabin, in_universe, "2026-11-30T08:00:00Z")
        .await
        .expect("watch");

    let scanned = discovery::scanned_ids(&pool).await.expect("ids");

    assert_eq!(scanned, [in_universe, watched]);
}

#[tokio::test]
async fn rows_read_an_instrument_outside_the_universe_without_a_fee() {
    let pool = db().await;
    let in_universe = instrument(&pool, "iShares Core MSCI World").await;
    let watched = instrument(&pool, "OP-Suomi Indeksi B").await;
    discovery::universe_add(&pool, in_universe, Some("0.20"), "2026-11-30T08:00:00Z")
        .await
        .expect("add");

    let rows = discovery::rows(&pool, &[in_universe, watched, 999])
        .await
        .expect("rows");

    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].name, "OP-Suomi Indeksi B");
    assert_eq!(rows[0].fee_percent, None);
    assert_eq!(rows[1].name, "iShares Core MSCI World");
    assert_eq!(rows[1].fee_percent.as_deref(), Some("0.20"));
}

#[tokio::test]
async fn the_days_notes_are_replaced_together() {
    let pool = db().await;
    let home = portfolio(&pool, "Home").await;
    let first = instrument(&pool, "iShares Core MSCI World").await;
    let second = instrument(&pool, "iShares Core S&P 500").await;

    discovery::store_notes(
        &pool,
        home,
        "2026-11-30",
        &[
            (first, "A cheap world fund.".to_owned()),
            (second, "A crowded one.".to_owned()),
        ],
        "gpt-4.1",
        "2026-11-30T08:10:00Z",
    )
    .await
    .expect("store");
    discovery::store_notes(
        &pool,
        home,
        "2026-11-30",
        &[(first, "Rewritten.".to_owned())],
        "gpt-4.1",
        "2026-11-30T09:10:00Z",
    )
    .await
    .expect("replace");

    let notes = discovery::notes(&pool, home, "2026-11-30")
        .await
        .expect("notes");
    assert_eq!(notes, [(first, "Rewritten.".to_owned())]);
    assert_eq!(
        discovery::last_note_day(&pool, home).await.expect("day"),
        Some("2026-11-30".to_owned())
    );
}
