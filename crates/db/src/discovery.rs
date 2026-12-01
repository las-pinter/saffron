//! Discovery: the investable universe, watchlists, scan metrics, and AI notes.

use sqlx::SqlitePool;

/// One universe instrument with its fee and the newest scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UniverseRow {
    /// The instrument.
    pub instrument_id: i64,
    /// Its name.
    pub name: String,
    /// Its kind, as stored.
    pub kind: String,
    /// Its ISIN, when known.
    pub isin: Option<String>,
    /// The currency its prices are quoted in.
    pub currency: String,
    /// Its asset class, when classified.
    pub asset_class: Option<String>,
    /// Its region, when classified.
    pub region: Option<String>,
    /// The primary listing's symbol, when it has a listing.
    pub symbol: Option<String>,
    /// The total expense ratio in percent, when known.
    pub fee_percent: Option<String>,
    /// The newest scan, when the instrument has prices.
    pub scan: Option<Scan>,
}

/// One instrument's scan metrics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    /// The local day the scan ran.
    pub day: String,
    /// The six-month return in percent.
    pub return_6m: String,
    /// The largest fall from a peak inside the window, in percent (positive).
    pub drawdown: String,
    /// The day the last price behind the figures belongs to.
    pub as_of: String,
    /// When the scan ran, as RFC 3339 UTC.
    pub checked_at: String,
}

type UniverseTuple = (
    i64,
    String,
    String,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// Adds `instrument_id` to the universe; a row that exists keeps its fee.
pub async fn universe_add(
    pool: &SqlitePool,
    instrument_id: i64,
    fee_percent: Option<&str>,
    now: &str,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "INSERT INTO universe (instrument_id, fee_percent, created_at)
         VALUES (?, ?, ?)
         ON CONFLICT (instrument_id) DO NOTHING",
    )
    .bind(instrument_id)
    .bind(fee_percent)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Removes an instrument from the universe.
pub async fn universe_remove(pool: &SqlitePool, instrument_id: i64) -> Result<bool, sqlx::Error> {
    let done = sqlx::query("DELETE FROM universe WHERE instrument_id = ?")
        .bind(instrument_id)
        .execute(pool)
        .await?;
    Ok(done.rows_affected() == 1)
}

/// Sets or clears one instrument's fee.
pub async fn set_fee(
    pool: &SqlitePool,
    instrument_id: i64,
    fee_percent: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query("UPDATE universe SET fee_percent = ? WHERE instrument_id = ?")
        .bind(fee_percent)
        .bind(instrument_id)
        .execute(pool)
        .await?;
    Ok(done.rows_affected() == 1)
}

/// The select list both universe reads share, so their tuples cannot drift.
macro_rules! select_rows {
    ($tail:literal) => {
        concat!(
            "SELECT i.id, i.name, i.kind, i.isin, i.currency, ",
            "i.asset_class, i.region, u.fee_percent, ",
            "s.day, s.return_6m, s.drawdown, s.as_of, s.checked_at, ",
            "(SELECT l.symbol FROM instrument_listings l ",
            "WHERE l.instrument_id = i.id ",
            "ORDER BY l.is_primary DESC, l.provider, l.symbol LIMIT 1) ",
            $tail
        )
    };
}

const SELECT_UNIVERSE: &str = select_rows!(
    "FROM universe u
     JOIN instruments i ON i.id = u.instrument_id
     LEFT JOIN scan_results s ON s.instrument_id = u.instrument_id
     ORDER BY i.name"
);

const SELECT_ROWS: &str = select_rows!(
    "FROM instruments i
     LEFT JOIN universe u ON u.instrument_id = i.id
     LEFT JOIN scan_results s ON s.instrument_id = i.id
     WHERE i.id IN (SELECT value FROM json_each(?1))
     ORDER BY i.name"
);

/// Every universe instrument with its fee and newest scan, by name.
pub async fn universe(pool: &SqlitePool) -> Result<Vec<UniverseRow>, sqlx::Error> {
    let rows: Vec<UniverseTuple> = sqlx::query_as(SELECT_UNIVERSE).fetch_all(pool).await?;
    Ok(rows.into_iter().map(universe_row).collect())
}

/// One universe tuple as a row, with the scan when all five columns are set.
fn universe_row(row: UniverseTuple) -> UniverseRow {
    UniverseRow {
        instrument_id: row.0,
        name: row.1,
        kind: row.2,
        isin: row.3,
        currency: row.4,
        asset_class: row.5,
        region: row.6,
        fee_percent: row.7,
        scan: match (row.8, row.9, row.10, row.11, row.12) {
            (Some(day), Some(return_6m), Some(drawdown), Some(as_of), Some(checked_at)) => {
                Some(Scan {
                    day,
                    return_6m,
                    drawdown,
                    as_of,
                    checked_at,
                })
            }
            _ => None,
        },
        symbol: row.13,
    }
}

/// The instruments a scan covers: the universe and every portfolio's watchlist.
pub async fn scanned_ids(pool: &SqlitePool) -> Result<Vec<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT instrument_id FROM universe
         UNION SELECT instrument_id FROM watchlist ORDER BY instrument_id",
    )
    .fetch_all(pool)
    .await
}

/// The universe-shaped rows of `ids`, with the fee only for an instrument in the
/// universe; instruments outside it come back with no fee.
pub async fn rows(pool: &SqlitePool, ids: &[i64]) -> Result<Vec<UniverseRow>, sqlx::Error> {
    let ids = serde_json::to_string(ids).map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    let rows: Vec<UniverseTuple> = sqlx::query_as(SELECT_ROWS)
        .bind(ids)
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(universe_row).collect())
}

/// Adds an instrument to a portfolio's watchlist.
pub async fn watchlist_add(
    pool: &SqlitePool,
    portfolio_id: i64,
    instrument_id: i64,
    now: &str,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "INSERT INTO watchlist (portfolio_id, instrument_id, created_at)
         VALUES (?, ?, ?)
         ON CONFLICT (portfolio_id, instrument_id) DO NOTHING",
    )
    .bind(portfolio_id)
    .bind(instrument_id)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Removes an instrument from a portfolio's watchlist.
pub async fn watchlist_remove(
    pool: &SqlitePool,
    portfolio_id: i64,
    instrument_id: i64,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query("DELETE FROM watchlist WHERE portfolio_id = ? AND instrument_id = ?")
        .bind(portfolio_id)
        .bind(instrument_id)
        .execute(pool)
        .await?;
    Ok(done.rows_affected() == 1)
}

/// The instruments on a portfolio's watchlist.
pub async fn watchlist(pool: &SqlitePool, portfolio_id: i64) -> Result<Vec<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT instrument_id FROM watchlist WHERE portfolio_id = ? ORDER BY instrument_id",
    )
    .bind(portfolio_id)
    .fetch_all(pool)
    .await
}

/// Stores one instrument's scan, replacing the earlier day.
pub async fn record_scan(
    pool: &SqlitePool,
    instrument_id: i64,
    scan: &Scan,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO scan_results (instrument_id, day, return_6m, drawdown, as_of, checked_at)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT (instrument_id) DO UPDATE SET
             day = excluded.day, return_6m = excluded.return_6m,
             drawdown = excluded.drawdown, as_of = excluded.as_of,
             checked_at = excluded.checked_at",
    )
    .bind(instrument_id)
    .bind(&scan.day)
    .bind(&scan.return_6m)
    .bind(&scan.drawdown)
    .bind(&scan.as_of)
    .bind(&scan.checked_at)
    .execute(pool)
    .await?;
    Ok(())
}

/// Removes one instrument's scan, so a window that lost its second close does
/// not leave months-old metrics on the page.
pub async fn clear_scan(pool: &SqlitePool, instrument_id: i64) -> Result<bool, sqlx::Error> {
    let done = sqlx::query("DELETE FROM scan_results WHERE instrument_id = ?")
        .bind(instrument_id)
        .execute(pool)
        .await?;
    Ok(done.rows_affected() == 1)
}

/// Stores the day's AI notes for a portfolio, replacing that day's earlier rows.
pub async fn store_notes(
    pool: &SqlitePool,
    portfolio_id: i64,
    day: &str,
    notes: &[(i64, String)],
    model: &str,
    now: &str,
) -> Result<(), sqlx::Error> {
    let mut transaction = pool.begin().await?;
    sqlx::query("DELETE FROM discovery_notes WHERE portfolio_id = ? AND day = ?")
        .bind(portfolio_id)
        .bind(day)
        .execute(&mut *transaction)
        .await?;
    for (instrument_id, note) in notes {
        sqlx::query(
            "INSERT INTO discovery_notes
                (portfolio_id, day, instrument_id, note, model, created_at)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(portfolio_id)
        .bind(day)
        .bind(instrument_id)
        .bind(note)
        .bind(model)
        .bind(now)
        .execute(&mut *transaction)
        .await?;
    }
    transaction.commit().await
}

/// The day's AI notes for a portfolio, keyed by instrument.
pub async fn notes(
    pool: &SqlitePool,
    portfolio_id: i64,
    day: &str,
) -> Result<Vec<(i64, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT instrument_id, note FROM discovery_notes
         WHERE portfolio_id = ? AND day = ? ORDER BY instrument_id",
    )
    .bind(portfolio_id)
    .bind(day)
    .fetch_all(pool)
    .await
}

/// The newest day any note exists for, or `None`.
pub async fn last_note_day(
    pool: &SqlitePool,
    portfolio_id: i64,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT day FROM discovery_notes WHERE portfolio_id = ? ORDER BY day DESC LIMIT 1",
    )
    .bind(portfolio_id)
    .fetch_optional(pool)
    .await
}
