//! A portfolio's written reasons for holding its instruments, with the day a
//! reason was marked broken.

use std::collections::HashMap;

use jiff::Timestamp;
use jiff::civil::Date;
use sqlx::{Sqlite, SqlitePool, Transaction};

use crate::time;

/// One holding's reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reason {
    /// The free text the owner wrote.
    pub reason: String,
    /// The day it was marked broken, or `None` while it holds.
    pub broken_at: Option<Date>,
    /// When the row last changed.
    pub updated_at: Timestamp,
}

/// Every reason `portfolio` holds, by instrument.
pub async fn all(pool: &SqlitePool, portfolio: i64) -> Result<HashMap<i64, Reason>, sqlx::Error> {
    let rows: Vec<(i64, String, Option<String>, String)> = sqlx::query_as(
        "SELECT instrument_id, reason, broken_at, updated_at FROM holding_reasons \
         WHERE portfolio_id = ?",
    )
    .bind(portfolio)
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|(instrument, reason, broken_at, updated_at)| {
            read((reason, broken_at, updated_at)).map(|row| (instrument, row))
        })
        .collect()
}

/// `portfolio`'s reason for `instrument`, when one was written.
pub async fn of(
    pool: &SqlitePool,
    portfolio: i64,
    instrument: i64,
) -> Result<Option<Reason>, sqlx::Error> {
    of_on(pool, portfolio, instrument).await
}

/// `portfolio`'s reason for `instrument` inside a transaction.
pub async fn of_in(
    tx: &mut Transaction<'_, Sqlite>,
    portfolio: i64,
    instrument: i64,
) -> Result<Option<Reason>, sqlx::Error> {
    of_on(&mut **tx, portfolio, instrument).await
}

/// The read, on any executor so a caller can hold a transaction.
async fn of_on<'e, E: sqlx::Executor<'e, Database = Sqlite>>(
    executor: E,
    portfolio: i64,
    instrument: i64,
) -> Result<Option<Reason>, sqlx::Error> {
    let row: Option<(String, Option<String>, String)> = sqlx::query_as(
        "SELECT reason, broken_at, updated_at FROM holding_reasons \
         WHERE portfolio_id = ? AND instrument_id = ?",
    )
    .bind(portfolio)
    .bind(instrument)
    .fetch_optional(executor)
    .await?;
    row.map(read).transpose()
}

/// Writes `portfolio`'s reason for `instrument`, replacing what stood.
pub async fn save(
    pool: &SqlitePool,
    portfolio: i64,
    instrument: i64,
    reason: &str,
    broken_at: Option<Date>,
    now: Timestamp,
) -> Result<(), sqlx::Error> {
    save_on(pool, portfolio, instrument, reason, broken_at, now).await
}

/// Writes the reason inside a transaction.
pub async fn save_in(
    tx: &mut Transaction<'_, Sqlite>,
    portfolio: i64,
    instrument: i64,
    reason: &str,
    broken_at: Option<Date>,
    now: Timestamp,
) -> Result<(), sqlx::Error> {
    save_on(&mut **tx, portfolio, instrument, reason, broken_at, now).await
}

/// The write, on any executor so a caller can hold a transaction.
async fn save_on<'e, E: sqlx::Executor<'e, Database = Sqlite>>(
    executor: E,
    portfolio: i64,
    instrument: i64,
    reason: &str,
    broken_at: Option<Date>,
    now: Timestamp,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO holding_reasons (portfolio_id, instrument_id, reason, broken_at, updated_at) \
         VALUES (?, ?, ?, ?, ?) \
         ON CONFLICT (portfolio_id, instrument_id) DO UPDATE SET \
           reason = excluded.reason, broken_at = excluded.broken_at, \
           updated_at = excluded.updated_at",
    )
    .bind(portfolio)
    .bind(instrument)
    .bind(reason)
    .bind(broken_at.map(|day| day.to_string()))
    .bind(time::to_text(now))
    .execute(executor)
    .await?;
    Ok(())
}

/// Removes `portfolio`'s reason for `instrument`; whether one stood.
pub async fn remove(
    pool: &SqlitePool,
    portfolio: i64,
    instrument: i64,
) -> Result<bool, sqlx::Error> {
    let done =
        sqlx::query("DELETE FROM holding_reasons WHERE portfolio_id = ? AND instrument_id = ?")
            .bind(portfolio)
            .bind(instrument)
            .execute(pool)
            .await?;
    Ok(done.rows_affected() > 0)
}

/// A stored row, whose day and timestamp must read.
fn read(row: (String, Option<String>, String)) -> Result<Reason, sqlx::Error> {
    let (reason, broken_at, updated_at) = row;
    let broken_at = broken_at
        .map(|day| {
            day.trim()
                .parse::<Date>()
                .map_err(|error| corrupt("broken_at", &format!("{day}: {error}")))
        })
        .transpose()?;
    Ok(Reason {
        reason,
        broken_at,
        updated_at: time::from_text(&updated_at)
            .map_err(|error| corrupt("updated_at", &error.to_string()))?,
    })
}

/// A stored value that does not read.
fn corrupt(column: &str, value: &str) -> sqlx::Error {
    sqlx::Error::Decode(format!("a stored holding reason {column} does not read: {value}").into())
}
