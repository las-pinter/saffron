//! A fund's breakdown: one row per dimension and key, with the source and the
//! day the figures are from.

use std::collections::HashSet;

use jiff::Timestamp;
use rust_decimal::Decimal;
use sqlx::SqlitePool;

use crate::decimal;

/// One weight in a fund's breakdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Weight {
    /// Which breakdown the weight belongs to.
    pub dimension: Dimension,
    /// The region, sector, currency, or holding name.
    pub key: String,
    /// Percent of the fund.
    pub weight: Decimal,
    /// Where the figure came from.
    pub source: Source,
    /// The day the source states, when it states one.
    pub as_of: Option<String>,
}

/// The breakdowns a fund can carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dimension {
    /// Where the fund invests.
    Region,
    /// What it invests in.
    Sector,
    /// The money it is exposed to.
    Currency,
    /// Its largest companies.
    Holding,
}

impl Dimension {
    /// The constant the database keeps.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Region => "region",
            Self::Sector => "sector",
            Self::Currency => "currency",
            Self::Holding => "holding",
        }
    }

    /// The dimension a stored constant names.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "region" => Some(Self::Region),
            "sector" => Some(Self::Sector),
            "currency" => Some(Self::Currency),
            "holding" => Some(Self::Holding),
            _ => None,
        }
    }
}

/// Where a set of weights came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// A person entered it.
    Hand,
    /// FT markets served it.
    Ft,
}

impl Source {
    /// The constant the database keeps.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hand => "hand",
            Self::Ft => "ft",
        }
    }

    /// The source a stored constant names.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "hand" => Some(Self::Hand),
            "ft" => Some(Self::Ft),
            _ => None,
        }
    }
}

/// Every weight stored for `instrument`, dimension by dimension and, inside a
/// dimension, largest first.
pub async fn of(pool: &SqlitePool, instrument: i64) -> Result<Vec<Weight>, sqlx::Error> {
    let rows: Vec<(String, String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT dimension, key, weight, source, as_of FROM instrument_breakdown \
         WHERE instrument_id = ?",
    )
    .bind(instrument)
    .fetch_all(pool)
    .await?;
    let mut weights = Vec::with_capacity(rows.len());
    for (dimension, key, weight, source, as_of) in rows {
        weights.push(Weight {
            dimension: stored_dimension(&dimension)?,
            weight: stored_weight(&key, &weight)?,
            key,
            source: stored_source(&source)?,
            as_of,
        });
    }
    weights.sort_by(|left, right| {
        let order = (left.dimension as u8).cmp(&(right.dimension as u8));
        order
            .then_with(|| right.weight.cmp(&left.weight))
            .then_with(|| left.key.cmp(&right.key))
    });
    Ok(weights)
}

/// The dimension a stored constant names. A row the schema forbids reads as a
/// storage error rather than disappearing from the fund's breakdown.
fn stored_dimension(text: &str) -> Result<Dimension, sqlx::Error> {
    Dimension::parse(text).ok_or_else(|| corrupt("dimension", text))
}

/// The source a stored constant names.
fn stored_source(text: &str) -> Result<Source, sqlx::Error> {
    Source::parse(text).ok_or_else(|| corrupt("source", text))
}

/// A stored weight. A row that does not parse is an error, so a fund never
/// loses a weight or reads as not broken down without a trace.
fn stored_weight(key: &str, text: &str) -> Result<Decimal, sqlx::Error> {
    decimal::from_text(text).map_err(|error| corrupt("weight", &format!("{key}: {error}")))
}

/// A stored value that does not read.
fn corrupt(column: &str, value: &str) -> sqlx::Error {
    sqlx::Error::Decode(Box::new(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        format!("a stored breakdown {column} does not read: {value}"),
    )))
}

/// Replaces `instrument`'s weights for `dimensions` with `weights`, in one
/// transaction: whatever source the old rows came from, a dimension the call
/// names is cleared first, so a hand entry never sits beside fetched rows, and
/// a dimension it leaves out keeps its stored rows.
pub async fn replace(
    pool: &SqlitePool,
    instrument: i64,
    dimensions: &[Dimension],
    weights: &[Weight],
) -> Result<(), sqlx::Error> {
    let mut transaction = pool.begin().await?;
    for dimension in dimensions {
        sqlx::query("DELETE FROM instrument_breakdown WHERE instrument_id = ? AND dimension = ?")
            .bind(instrument)
            .bind(dimension.as_str())
            .execute(&mut *transaction)
            .await?;
    }
    for weight in weights {
        sqlx::query(
            "INSERT INTO instrument_breakdown (instrument_id, dimension, key, weight, source, as_of) \
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(instrument)
        .bind(weight.dimension.as_str())
        .bind(&weight.key)
        .bind(decimal::to_text(weight.weight))
        .bind(weight.source.as_str())
        .bind(weight.as_of.as_deref())
        .execute(&mut *transaction)
        .await?;
    }
    transaction.commit().await
}

/// Stores weights that a fetch read, never over a hand entry: a dimension that
/// has hand rows keeps them whole, and every fetched dimension is replaced
/// whole. Returns how many rows were stored.
pub async fn store_fetched(
    pool: &SqlitePool,
    instrument: i64,
    weights: &[Weight],
) -> Result<usize, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let hand: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT dimension FROM instrument_breakdown \
         WHERE instrument_id = ? AND source = 'hand'",
    )
    .bind(instrument)
    .fetch_all(&mut *transaction)
    .await?;
    let hand: HashSet<String> = hand.into_iter().collect();
    let kept: Vec<&Weight> = weights
        .iter()
        .filter(|weight| !hand.contains(weight.dimension.as_str()))
        .collect();
    // Every dimension the fetch answers is replaced whole, so a table that
    // disappears from the page does not leave its old rows behind.
    let dimensions: HashSet<&str> = FETCHED_DIMENSIONS
        .iter()
        .map(|dimension| dimension.as_str())
        .collect();
    for dimension in &dimensions {
        sqlx::query(
            "DELETE FROM instrument_breakdown \
             WHERE instrument_id = ? AND dimension = ? AND source = 'ft'",
        )
        .bind(instrument)
        .bind(dimension)
        .execute(&mut *transaction)
        .await?;
    }
    for weight in &kept {
        sqlx::query(
            "INSERT OR REPLACE INTO instrument_breakdown \
               (instrument_id, dimension, key, weight, source, as_of) \
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(instrument)
        .bind(weight.dimension.as_str())
        .bind(&weight.key)
        .bind(decimal::to_text(weight.weight))
        .bind(weight.source.as_str())
        .bind(weight.as_of.as_deref())
        .execute(&mut *transaction)
        .await?;
    }
    transaction.commit().await?;
    Ok(kept.len())
}

/// The dimensions a fetch answers, each replaced whole on every fetch.
const FETCHED_DIMENSIONS: [Dimension; 3] =
    [Dimension::Region, Dimension::Sector, Dimension::Holding];

/// The funds and ETFs with an ISIN that no fetch has tried since `before`, which
/// a breakdown fetch can ask FT for now.
pub async fn due(pool: &SqlitePool, before: Timestamp) -> Result<Vec<(i64, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT i.id, i.isin FROM instruments i \
         LEFT JOIN breakdown_attempts a ON a.instrument_id = i.id \
         WHERE i.isin IS NOT NULL AND i.kind IN ('fund', 'etf') \
           AND (a.attempted_at IS NULL OR a.attempted_at < ?) \
         ORDER BY i.id",
    )
    .bind(crate::time::to_text(before))
    .fetch_all(pool)
    .await
}

/// When a fetch last tried `instrument`.
pub async fn last_attempt(
    pool: &SqlitePool,
    instrument: i64,
) -> Result<Option<Timestamp>, sqlx::Error> {
    let row: Option<String> =
        sqlx::query_scalar("SELECT attempted_at FROM breakdown_attempts WHERE instrument_id = ?")
            .bind(instrument)
            .fetch_optional(pool)
            .await?;
    Ok(row.and_then(|at| crate::time::from_text(&at).ok()))
}

/// Records a fetch attempt on `instrument`.
pub async fn record_attempt(
    pool: &SqlitePool,
    instrument: i64,
    at: Timestamp,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO breakdown_attempts (instrument_id, attempted_at) VALUES (?, ?) \
         ON CONFLICT (instrument_id) DO UPDATE SET attempted_at = excluded.attempted_at",
    )
    .bind(instrument)
    .bind(crate::time::to_text(at))
    .execute(pool)
    .await?;
    Ok(())
}
