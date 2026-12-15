//! Weekly risk reviews: one per portfolio and week, never rewritten.

use sqlx::SqlitePool;

/// One stored review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    /// Row id.
    pub id: i64,
    /// The portfolio it reviews.
    pub portfolio_id: i64,
    /// The Sunday it was written on, as the local civil date YYYY-MM-DD.
    pub week: String,
    /// The figures, as JSON.
    pub facts: String,
    /// The AI note, when a provider answered.
    pub note: Option<String>,
    /// The model that wrote the note.
    pub model: Option<String>,
    /// When it was stored, as RFC 3339 UTC.
    pub created_at: String,
}

type Row = (
    i64,
    i64,
    String,
    String,
    Option<String>,
    Option<String>,
    String,
);

/// Stores `review` unless the portfolio already has one for its week; returns
/// the stored row, or `None` when the week was already written.
pub async fn insert(pool: &SqlitePool, review: &Review) -> Result<Option<Review>, sqlx::Error> {
    let id: Option<i64> = sqlx::query_scalar(
        "INSERT INTO weekly_reviews (portfolio_id, week, facts, note, model, created_at)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT (portfolio_id, week) DO NOTHING
         RETURNING id",
    )
    .bind(review.portfolio_id)
    .bind(&review.week)
    .bind(&review.facts)
    .bind(&review.note)
    .bind(&review.model)
    .bind(&review.created_at)
    .fetch_optional(pool)
    .await?;
    Ok(id.map(|id| Review {
        id,
        ..review.clone()
    }))
}

/// Whether the portfolio's review for `week` is stored.
pub async fn exists(pool: &SqlitePool, portfolio_id: i64, week: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM weekly_reviews WHERE portfolio_id = ? AND week = ?)",
    )
    .bind(portfolio_id)
    .bind(week)
    .fetch_one(pool)
    .await
}

/// The portfolio's newest reviews, newest first.
pub async fn history(
    pool: &SqlitePool,
    portfolio_id: i64,
    limit: i64,
) -> Result<Vec<Review>, sqlx::Error> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, portfolio_id, week, facts, note, model, created_at FROM weekly_reviews
         WHERE portfolio_id = ? ORDER BY week DESC, id DESC LIMIT ?",
    )
    .bind(portfolio_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(from_row).collect())
}

fn from_row((id, portfolio_id, week, facts, note, model, created_at): Row) -> Review {
    Review {
        id,
        portfolio_id,
        week,
        facts,
        note,
        model,
        created_at,
    }
}
