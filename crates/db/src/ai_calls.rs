//! The AI call log and the month's spend.

use rust_decimal::Decimal;
use sqlx::SqlitePool;

/// How a call ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// The provider answered.
    Ok,
    /// The provider failed.
    Error,
    /// The monthly cap stopped the call before it was sent.
    Refused,
}

impl Status {
    /// The stored text.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Error => "error",
            Self::Refused => "refused",
        }
    }

    /// The status named `text`, if there is one.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "ok" => Some(Self::Ok),
            "error" => Some(Self::Error),
            "refused" => Some(Self::Refused),
            _ => None,
        }
    }
}

/// One call as it is recorded.
#[derive(Debug, Clone, Copy)]
pub struct Entry<'a> {
    /// When the call was made, as RFC 3339 UTC.
    pub at: &'a str,
    /// Who asked; `None` for a scheduled job.
    pub user_id: Option<i64>,
    /// The provider name.
    pub provider: &'a str,
    /// The model id.
    pub model: &'a str,
    /// What the call was for, such as `digest` or `ask`.
    pub purpose: &'a str,
    /// The input tokens the provider counted.
    pub input_tokens: u64,
    /// The output tokens the provider counted.
    pub output_tokens: u64,
    /// The EUR cost.
    pub cost_eur: Decimal,
    /// How long the call took.
    pub duration_ms: u64,
    /// How it ended.
    pub status: Status,
    /// The error code of a failed call.
    pub error_code: Option<&'a str>,
    /// Whether the model had a price.
    pub price_known: bool,
}

/// A stored call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    /// Its row id.
    pub id: i64,
    /// When the call was made.
    pub at: String,
    /// Who asked.
    pub user_id: Option<i64>,
    /// The provider name.
    pub provider: String,
    /// The model id.
    pub model: String,
    /// What the call was for.
    pub purpose: String,
    /// The input tokens.
    pub input_tokens: i64,
    /// The output tokens.
    pub output_tokens: i64,
    /// The EUR cost.
    pub cost_eur: Decimal,
    /// How long the call took.
    pub duration_ms: i64,
    /// How it ended.
    pub status: String,
    /// The error code of a failed call.
    pub error_code: Option<String>,
    /// Whether the model had a price; an unpriced call costs nothing.
    pub price_known: bool,
}

/// One row of the call log read.
type CallRow = (
    i64,
    String,
    Option<i64>,
    String,
    String,
    String,
    i64,
    i64,
    String,
    i64,
    String,
    Option<String>,
    i64,
);

/// Appends one call.
pub async fn record(pool: &SqlitePool, entry: &Entry<'_>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ai_calls
            (at, user_id, provider, model, purpose, input_tokens, output_tokens, cost_eur,
             duration_ms, status, error_code, price_known)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(entry.at)
    .bind(entry.user_id)
    .bind(entry.provider)
    .bind(entry.model)
    .bind(entry.purpose)
    .bind(count(entry.input_tokens))
    .bind(count(entry.output_tokens))
    .bind(entry.cost_eur.to_string())
    .bind(count(entry.duration_ms))
    .bind(entry.status.as_str())
    .bind(entry.error_code)
    .bind(i64::from(entry.price_known))
    .execute(pool)
    .await?;
    Ok(())
}

/// The EUR spent by the calls made since `at`.
pub async fn spent_since(pool: &SqlitePool, at: &str) -> Result<Decimal, sqlx::Error> {
    let costs: Vec<String> = sqlx::query_scalar("SELECT cost_eur FROM ai_calls WHERE at >= ?")
        .bind(at)
        .fetch_all(pool)
        .await?;
    let mut total = Decimal::ZERO;
    for text in costs {
        total += text.parse::<Decimal>().map_err(|error| {
            sqlx::Error::Protocol(format!("ai_calls.cost_eur {text:?}: {error}"))
        })?;
    }
    Ok(total)
}

/// The newest calls of `user_id`.
pub async fn recent(pool: &SqlitePool, user_id: i64, limit: i64) -> Result<Vec<Call>, sqlx::Error> {
    let rows: Vec<CallRow> = sqlx::query_as(
        "SELECT id, at, user_id, provider, model, purpose, input_tokens, output_tokens,
                cost_eur, duration_ms, status, error_code, price_known
         FROM ai_calls WHERE user_id = ? ORDER BY at DESC, id DESC LIMIT ?",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(call_of).collect()
}

/// The newest calls of every user, and of the scheduled jobs.
pub async fn recent_all(pool: &SqlitePool, limit: i64) -> Result<Vec<Call>, sqlx::Error> {
    let rows: Vec<CallRow> = sqlx::query_as(
        "SELECT id, at, user_id, provider, model, purpose, input_tokens, output_tokens,
                cost_eur, duration_ms, status, error_code, price_known
         FROM ai_calls ORDER BY at DESC, id DESC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(call_of).collect()
}

/// One read row as the stored call.
fn call_of(row: CallRow) -> Result<Call, sqlx::Error> {
    let (
        id,
        at,
        user_id,
        provider,
        model,
        purpose,
        input_tokens,
        output_tokens,
        cost_eur,
        duration_ms,
        status,
        error_code,
        price_known,
    ) = row;
    Ok(Call {
        id,
        at,
        user_id,
        provider,
        model,
        purpose,
        input_tokens,
        output_tokens,
        cost_eur: cost_eur.parse().map_err(|error| {
            sqlx::Error::Protocol(format!("ai_calls.cost_eur {cost_eur:?}: {error}"))
        })?,
        duration_ms,
        status,
        error_code,
        price_known: price_known != 0,
    })
}

/// Deletes calls made before `at`; returns how many rows went.
pub async fn prune(pool: &SqlitePool, at: &str) -> Result<u64, sqlx::Error> {
    let gone = sqlx::query("DELETE FROM ai_calls WHERE at < ?")
        .bind(at)
        .execute(pool)
        .await?
        .rows_affected();
    Ok(gone)
}

fn count(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}
