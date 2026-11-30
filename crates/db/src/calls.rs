//! AI investment calls: the model's verdict on one instrument, frozen with the
//! prices it saw.
//!
//! A call stores a direction (buy, hold, sell), a confidence, the reasons, one
//! invalidation condition, and the data items the model used, beside the
//! instrument and benchmark prices at the time. The track record is not stored:
//! it is scored from these frozen prices and later stored prices on read.

use sqlx::SqlitePool;

use crate::news_analysis::Confidence;

/// Which way the model leans on the instrument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Buy or add.
    Buy,
    /// Keep what is held.
    Hold,
    /// Sell or avoid.
    Sell,
}

impl Direction {
    /// The name stored in the database.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Buy => "buy",
            Self::Hold => "hold",
            Self::Sell => "sell",
        }
    }

    /// The direction a stored name stands for.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "buy" => Some(Self::Buy),
            "hold" => Some(Self::Hold),
            "sell" => Some(Self::Sell),
            _ => None,
        }
    }
}

/// One stored call, with the names its ids stand for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    /// Row id.
    pub id: i64,
    /// The portfolio the call was made for.
    pub portfolio_id: i64,
    /// The instrument called.
    pub instrument_id: i64,
    /// The instrument's name at read time.
    pub instrument_name: String,
    /// Who asked; `None` for a call made by a job.
    pub user_id: Option<i64>,
    /// Which way the model leans.
    pub direction: Direction,
    /// How sure it is.
    pub confidence: Confidence,
    /// The reasons it gave.
    pub reasons: Vec<String>,
    /// What would prove the call wrong.
    pub invalidation: String,
    /// The data items it says it used.
    pub data_used: Vec<String>,
    /// The instrument's close when the call was made.
    pub price: String,
    /// The trading day that close belongs to.
    pub price_date: String,
    /// The currency of [`Self::price`].
    pub currency: String,
    /// The benchmark the call is scored against.
    pub benchmark_instrument_id: i64,
    /// The benchmark's name at read time.
    pub benchmark_name: String,
    /// The benchmark's close when the call was made.
    pub benchmark_price: String,
    /// The trading day that close belongs to.
    pub benchmark_price_date: String,
    /// The currency of [`Self::benchmark_price`].
    pub benchmark_currency: String,
    /// When the call was made, as RFC 3339 UTC text.
    pub called_at: String,
    /// The local civil date of the call, YYYY-MM-DD.
    pub called_on: String,
    /// The model that made the call.
    pub model: String,
}

/// A call to store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewCall {
    /// The portfolio the call is made for.
    pub portfolio_id: i64,
    /// The instrument called.
    pub instrument_id: i64,
    /// Who asked.
    pub user_id: Option<i64>,
    /// Which way the model leans.
    pub direction: Direction,
    /// How sure it is.
    pub confidence: Confidence,
    /// The reasons it gave.
    pub reasons: Vec<String>,
    /// What would prove the call wrong.
    pub invalidation: String,
    /// The data items it says it used.
    pub data_used: Vec<String>,
    /// The instrument's close.
    pub price: String,
    /// The trading day that close belongs to.
    pub price_date: String,
    /// The currency of [`Self::price`].
    pub currency: String,
    /// The benchmark the call is scored against.
    pub benchmark_instrument_id: i64,
    /// The benchmark's close.
    pub benchmark_price: String,
    /// The trading day that close belongs to.
    pub benchmark_price_date: String,
    /// The currency of [`Self::benchmark_price`].
    pub benchmark_currency: String,
    /// When the call was made, as RFC 3339 UTC text.
    pub called_at: String,
    /// The local civil date of the call, YYYY-MM-DD.
    pub called_on: String,
    /// The model that made the call.
    pub model: String,
}

#[derive(Debug, sqlx::FromRow)]
struct CallRow {
    id: i64,
    portfolio_id: i64,
    instrument_id: i64,
    instrument_name: String,
    user_id: Option<i64>,
    direction: String,
    confidence: String,
    reasons: String,
    invalidation: String,
    data_used: String,
    price: String,
    price_date: String,
    currency: String,
    benchmark_instrument_id: i64,
    benchmark_name: String,
    benchmark_price: String,
    benchmark_price_date: String,
    benchmark_currency: String,
    called_at: String,
    called_on: String,
    model: String,
}

/// The call select with its filter and order appended, kept static so sqlx
/// audits it.
macro_rules! select {
    ($tail:literal) => {
        concat!(
            "SELECT c.id, c.portfolio_id, c.instrument_id, i.name AS instrument_name, ",
            "c.user_id, c.direction, c.confidence, c.reasons, c.invalidation, c.data_used, ",
            "c.price, c.price_date, c.currency, c.benchmark_instrument_id, ",
            "b.name AS benchmark_name, c.benchmark_price, c.benchmark_price_date, ",
            "c.benchmark_currency, c.called_at, c.called_on, c.model ",
            "FROM calls c ",
            "JOIN instruments i ON i.id = c.instrument_id ",
            "JOIN instruments b ON b.id = c.benchmark_instrument_id ",
            $tail
        )
    };
}

const SELECT_BY_ID: &str = select!("WHERE c.id = ?");
const SELECT_PORTFOLIO: &str =
    select!("WHERE c.portfolio_id = ? ORDER BY c.called_at DESC, c.id DESC LIMIT ?");
const SELECT_DAY: &str =
    select!("WHERE c.portfolio_id = ? AND c.instrument_id = ? AND c.called_on = ?");

/// Stores `call`; `None` when the instrument already has a call today, so the
/// one-per-local-day rule holds even when two requests race.
pub async fn insert(pool: &SqlitePool, call: &NewCall) -> Result<Option<Call>, sqlx::Error> {
    let reasons = serde_json::to_string(&call.reasons)
        .map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    let data_used = serde_json::to_string(&call.data_used)
        .map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    let id: Option<i64> = sqlx::query_scalar(
        "INSERT INTO calls
            (portfolio_id, instrument_id, user_id, direction, confidence, reasons,
             invalidation, data_used, price, price_date, currency,
             benchmark_instrument_id, benchmark_price, benchmark_price_date,
             benchmark_currency, called_at, called_on, model)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (portfolio_id, instrument_id, called_on) DO NOTHING
         RETURNING id",
    )
    .bind(call.portfolio_id)
    .bind(call.instrument_id)
    .bind(call.user_id)
    .bind(call.direction.as_str())
    .bind(call.confidence.as_str())
    .bind(&reasons)
    .bind(&call.invalidation)
    .bind(&data_used)
    .bind(&call.price)
    .bind(&call.price_date)
    .bind(&call.currency)
    .bind(call.benchmark_instrument_id)
    .bind(&call.benchmark_price)
    .bind(&call.benchmark_price_date)
    .bind(&call.benchmark_currency)
    .bind(&call.called_at)
    .bind(&call.called_on)
    .bind(&call.model)
    .fetch_optional(pool)
    .await?;
    let Some(id) = id else {
        return Ok(None);
    };
    let row: CallRow = sqlx::query_as(SELECT_BY_ID)
        .bind(id)
        .fetch_one(pool)
        .await?;
    row.into_call().map(Some)
}

/// The call `instrument_id` already has on `called_on`, if any.
pub async fn on_day(
    pool: &SqlitePool,
    portfolio_id: i64,
    instrument_id: i64,
    called_on: &str,
) -> Result<Option<Call>, sqlx::Error> {
    let row: Option<CallRow> = sqlx::query_as(SELECT_DAY)
        .bind(portfolio_id)
        .bind(instrument_id)
        .bind(called_on)
        .fetch_optional(pool)
        .await?;
    row.map(CallRow::into_call).transpose()
}

/// The portfolio's calls, newest first.
pub async fn for_portfolio(
    pool: &SqlitePool,
    portfolio_id: i64,
    limit: i64,
) -> Result<Vec<Call>, sqlx::Error> {
    let rows: Vec<CallRow> = sqlx::query_as(SELECT_PORTFOLIO)
        .bind(portfolio_id)
        .bind(limit)
        .fetch_all(pool)
        .await?;
    rows.into_iter().map(CallRow::into_call).collect()
}

impl CallRow {
    fn into_call(self) -> Result<Call, sqlx::Error> {
        let direction = Direction::parse(&self.direction).ok_or_else(|| {
            sqlx::Error::Protocol(format!("stored direction {:?}", self.direction))
        })?;
        let confidence = Confidence::parse(&self.confidence).ok_or_else(|| {
            sqlx::Error::Protocol(format!("stored confidence {:?}", self.confidence))
        })?;
        Ok(Call {
            id: self.id,
            portfolio_id: self.portfolio_id,
            instrument_id: self.instrument_id,
            instrument_name: self.instrument_name,
            user_id: self.user_id,
            direction,
            confidence,
            reasons: strings(&self.reasons)?,
            invalidation: self.invalidation,
            data_used: strings(&self.data_used)?,
            price: self.price,
            price_date: self.price_date,
            currency: self.currency,
            benchmark_instrument_id: self.benchmark_instrument_id,
            benchmark_name: self.benchmark_name,
            benchmark_price: self.benchmark_price,
            benchmark_price_date: self.benchmark_price_date,
            benchmark_currency: self.benchmark_currency,
            called_at: self.called_at,
            called_on: self.called_on,
            model: self.model,
        })
    }
}

/// The strings of a stored JSON array.
fn strings(text: &str) -> Result<Vec<String>, sqlx::Error> {
    serde_json::from_str(text).map_err(|error| {
        sqlx::Error::Protocol(format!("a stored string list is unreadable: {error}"))
    })
}
