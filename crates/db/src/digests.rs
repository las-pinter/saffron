//! Daily digests: one brief per portfolio and local day.

use sqlx::SqlitePool;

/// One stored digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Digest {
    /// Row id.
    pub id: i64,
    /// The portfolio it was written for.
    pub portfolio_id: i64,
    /// The local civil date, YYYY-MM-DD.
    pub day: String,
    /// The brief.
    pub text: String,
    /// The model that wrote it.
    pub model: String,
    /// When it was stored, as RFC 3339 UTC.
    pub created_at: String,
}

type Row = (i64, i64, String, String, String, String);

/// Stores `digest`, replacing an earlier one for the same portfolio and day.
pub async fn store(pool: &SqlitePool, digest: &Digest) -> Result<Digest, sqlx::Error> {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO digests (portfolio_id, day, text, model, created_at)
         VALUES (?, ?, ?, ?, ?)
         ON CONFLICT (portfolio_id, day) DO UPDATE SET
             text = excluded.text, model = excluded.model,
             created_at = excluded.created_at
         RETURNING id",
    )
    .bind(digest.portfolio_id)
    .bind(&digest.day)
    .bind(&digest.text)
    .bind(&digest.model)
    .bind(&digest.created_at)
    .fetch_one(pool)
    .await?;
    Ok(Digest {
        id,
        ..digest.clone()
    })
}

/// The portfolio's newest digest, if it has one.
pub async fn latest(pool: &SqlitePool, portfolio_id: i64) -> Result<Option<Digest>, sqlx::Error> {
    let row: Option<Row> = sqlx::query_as(
        "SELECT id, portfolio_id, day, text, model, created_at FROM digests
         WHERE portfolio_id = ? ORDER BY day DESC, id DESC LIMIT 1",
    )
    .bind(portfolio_id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(from_row))
}

/// The portfolio's newest digests, newest first.
pub async fn history(
    pool: &SqlitePool,
    portfolio_id: i64,
    limit: i64,
) -> Result<Vec<Digest>, sqlx::Error> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, portfolio_id, day, text, model, created_at FROM digests
         WHERE portfolio_id = ? ORDER BY day DESC, id DESC LIMIT ?",
    )
    .bind(portfolio_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(from_row).collect())
}

fn from_row((id, portfolio_id, day, text, model, created_at): Row) -> Digest {
    Digest {
        id,
        portfolio_id,
        day,
        text,
        model,
        created_at,
    }
}
