//! A fund's breakdown: one row per dimension and key, with the source and the
//! day the figures are from.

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
