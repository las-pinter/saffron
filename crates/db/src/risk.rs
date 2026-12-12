//! A portfolio's risk thresholds: the amber and red lines it keeps, over the
//! defaults.

use std::collections::HashMap;

use rust_decimal::Decimal;
use saffron_core::risk::{Figure, Thresholds};
use sqlx::SqlitePool;

use crate::decimal;

/// Reads `portfolio`'s stored thresholds, by figure. A figure with no row is
/// absent and reads its default; a row that does not read is an error, so a
/// custom line never silently falls back to the default.
pub async fn thresholds(
    pool: &SqlitePool,
    portfolio: i64,
) -> Result<HashMap<Figure, Thresholds>, sqlx::Error> {
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT figure, amber, red FROM portfolio_risk_thresholds WHERE portfolio_id = ?",
    )
    .bind(portfolio)
    .fetch_all(pool)
    .await?;
    let mut thresholds = HashMap::with_capacity(rows.len());
    for (figure, amber, red) in rows {
        let parsed = Figure::parse(&figure)
            .ok_or_else(|| sqlx::Error::Decode(format!("unknown risk figure `{figure}`").into()))?;
        let lines = Thresholds {
            amber: stored(&figure, "amber", &amber)?,
            red: stored(&figure, "red", &red)?,
        };
        thresholds.insert(parsed, lines);
    }
    Ok(thresholds)
}

/// Stores `thresholds` for `portfolio` in one transaction, replacing the rows of
/// every figure named; a figure not named keeps its stored line or its default.
pub async fn store(
    pool: &SqlitePool,
    portfolio: i64,
    thresholds: &[(Figure, Thresholds)],
) -> Result<(), sqlx::Error> {
    let mut transaction = pool.begin().await?;
    for (figure, lines) in thresholds {
        sqlx::query(
            "INSERT INTO portfolio_risk_thresholds (portfolio_id, figure, amber, red) \
             VALUES (?, ?, ?, ?) \
             ON CONFLICT (portfolio_id, figure) DO UPDATE SET \
               amber = excluded.amber, red = excluded.red",
        )
        .bind(portfolio)
        .bind(figure.as_str())
        .bind(decimal::to_text(lines.amber))
        .bind(decimal::to_text(lines.red))
        .execute(&mut *transaction)
        .await?;
    }
    transaction.commit().await
}

/// A stored threshold.
fn stored(figure: &str, name: &str, text: &str) -> Result<Decimal, sqlx::Error> {
    decimal::from_text(text)
        .map_err(|error| corrupt(&format!("{name} of `{figure}`"), &error.to_string()))
}

/// A stored value that does not read.
fn corrupt(what: &str, value: &str) -> sqlx::Error {
    sqlx::Error::Decode(format!("stored risk threshold {what}: {value}").into())
}
