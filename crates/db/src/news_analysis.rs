//! The model's reading of one news item for one portfolio.
//!
//! A reading is made once per item and portfolio: the summary, the sentiment, the
//! impact 1-5 on that portfolio's position, and the confidence. The alert that a
//! high-impact reading raises is an `alerts` row, not stored here.

use sqlx::{QueryBuilder, SqlitePool};

use crate::alerts::NewAlert;

/// Which way the news points for the position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sentiment {
    /// Bad for the position.
    Negative,
    /// Neither way.
    Neutral,
    /// Good for the position.
    Positive,
}

impl Sentiment {
    /// The name stored in the database.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Negative => "negative",
            Self::Neutral => "neutral",
            Self::Positive => "positive",
        }
    }

    /// The sentiment a stored name stands for.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "negative" => Some(Self::Negative),
            "neutral" => Some(Self::Neutral),
            "positive" => Some(Self::Positive),
            _ => None,
        }
    }
}

/// How sure the model is of its reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confidence {
    /// Thin evidence.
    Low,
    /// Some evidence.
    Medium,
    /// Clear evidence.
    High,
}

impl Confidence {
    /// The name stored in the database.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    /// The confidence a stored name stands for.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            _ => None,
        }
    }
}

/// One stored reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Analysis {
    /// The news item read.
    pub news_id: i64,
    /// The portfolio the impact is judged for.
    pub portfolio_id: i64,
    /// The model that read it.
    pub model: String,
    /// One or two sentences on what the item means.
    pub summary: String,
    /// Which way it points.
    pub sentiment: Sentiment,
    /// How much it changes the outlook, 1 to 5.
    pub impact: i64,
    /// How sure the model is.
    pub confidence: Confidence,
    /// When it was stored.
    pub created_at: String,
}

/// The most tries an item gets before it is left alone.
pub const MAX_ATTEMPTS: i64 = 3;

/// What one store did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stored {
    /// Whether the reading was inserted.
    pub reading: bool,
    /// The alert's id, when one fired.
    pub alert: Option<i64>,
}

/// Stores `analysis` for a reading nobody alerts on.
pub async fn record(pool: &SqlitePool, analysis: &Analysis) -> Result<(), sqlx::Error> {
    record_with_alert(pool, analysis, None, "", "").await?;
    Ok(())
}

/// Stores `analysis` and, when `alert` is set and its cooldown has passed, the
/// alert in the same transaction; returns what was stored.
///
/// One transaction, because a stored reading is never read again: an alert that
/// failed to store beside it would be lost for good.
pub async fn record_with_alert(
    pool: &SqlitePool,
    analysis: &Analysis,
    alert: Option<&NewAlert>,
    fired_at: &str,
    since: &str,
) -> Result<Stored, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let inserted = sqlx::query(
        "INSERT INTO news_analysis
            (news_id, portfolio_id, model, summary, sentiment, impact, confidence, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (news_id, portfolio_id) DO NOTHING",
    )
    .bind(analysis.news_id)
    .bind(analysis.portfolio_id)
    .bind(&analysis.model)
    .bind(&analysis.summary)
    .bind(analysis.sentiment.as_str())
    .bind(analysis.impact)
    .bind(analysis.confidence.as_str())
    .bind(&analysis.created_at)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    let alert = match alert {
        Some(alert) if inserted == 1 => {
            crate::alerts::record_on(&mut tx, alert, fired_at, since).await?
        }
        _ => None,
    };
    tx.commit().await?;
    Ok(Stored {
        reading: inserted == 1,
        alert,
    })
}

/// Counts one failed try of `news_id` for `portfolio_id`.
pub async fn note_attempt(
    pool: &SqlitePool,
    news_id: i64,
    portfolio_id: i64,
    at: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO news_analysis_attempts (news_id, portfolio_id, attempts, last_at)
         VALUES (?, ?, 1, ?)
         ON CONFLICT (news_id, portfolio_id) DO UPDATE SET
             attempts = attempts + 1, last_at = excluded.last_at",
    )
    .bind(news_id)
    .bind(portfolio_id)
    .bind(at)
    .execute(pool)
    .await?;
    Ok(())
}

type AnalysisRow = (i64, i64, String, String, String, i64, String, String);

/// The readings `portfolio_id` holds for `news_ids`, oldest first.
pub async fn analyses(
    pool: &SqlitePool,
    portfolio_id: i64,
    news_ids: &[i64],
) -> Result<Vec<Analysis>, sqlx::Error> {
    if news_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut query = QueryBuilder::new(
        "SELECT news_id, portfolio_id, model, summary, sentiment, impact, confidence, created_at
         FROM news_analysis WHERE portfolio_id = ",
    );
    query.push_bind(portfolio_id);
    query.push(" AND news_id IN (");
    let mut separated = query.separated(", ");
    for id in news_ids {
        separated.push_bind(*id);
    }
    separated.push_unseparated(") ORDER BY id");
    let rows: Vec<AnalysisRow> = query
        .build_query_as::<AnalysisRow>()
        .fetch_all(pool)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for (news_id, portfolio_id, model, summary, sentiment, impact, confidence, created_at) in rows {
        let sentiment = Sentiment::parse(&sentiment)
            .ok_or_else(|| sqlx::Error::Protocol(format!("stored sentiment {sentiment:?}")))?;
        let confidence = Confidence::parse(&confidence)
            .ok_or_else(|| sqlx::Error::Protocol(format!("stored confidence {confidence:?}")))?;
        out.push(Analysis {
            news_id,
            portfolio_id,
            model,
            summary,
            sentiment,
            impact,
            confidence,
            created_at,
        });
    }
    Ok(out)
}
