//! AI outlooks: the model's risks, scenarios, and event probabilities for one
//! instrument inside a portfolio, frozen with the prices it saw.
//!
//! An outlook is one row plus one row per horizon; the probabilities are not
//! scored on write but read later against the returns the events actually
//! produced, so they are stored exactly as the model stated them.

use sqlx::SqlitePool;

/// One horizon: the data odds the prompt carried, then the model's three event
/// probabilities, each in 0..1.
#[derive(Debug, Clone, PartialEq)]
pub struct Horizon {
    /// The horizon, in years.
    pub years: i64,
    /// How many past periods the prompt carried; zero means none.
    pub periods: usize,
    /// The share of periods ending above their start, in percent.
    pub positive_percent: String,
    /// The share beating the benchmark, in percent, when measured.
    pub beat_percent: Option<String>,
    /// How many periods the benchmark share was measured over.
    pub beat_periods: Option<usize>,
    /// The share falling twenty percent or more inside, in percent.
    pub fell_percent: String,
    /// The best, median, and worst period return, in percent.
    pub best_percent: Option<String>,
    /// The median period return, in percent.
    pub median_percent: Option<String>,
    /// The worst period return, in percent.
    pub worst_percent: Option<String>,
    /// `instrument`, `stand_in`, or `none`.
    pub source: String,
    /// The stand-in the figures rest on, when `source` is `stand_in`.
    pub stand_in_symbol: Option<String>,
    /// The chance the return is above zero.
    pub positive: f64,
    /// The chance the instrument beats the benchmark.
    pub beats_benchmark: f64,
    /// The chance it falls twenty percent or more from its start.
    pub falls_20: f64,
}

/// One stored outlook, with the names its ids stand for.
#[derive(Debug, Clone, PartialEq)]
pub struct Outlook {
    /// Row id.
    pub id: i64,
    /// The portfolio the outlook was written for.
    pub portfolio_id: i64,
    /// The instrument the outlook is about.
    pub instrument_id: i64,
    /// The instrument's name at read time.
    pub instrument_name: String,
    /// Who asked.
    pub user_id: Option<i64>,
    /// The risks the model named.
    pub risks: Vec<String>,
    /// The bull scenario.
    pub bull: String,
    /// The base scenario.
    pub base: String,
    /// The bear scenario.
    pub bear: String,
    /// The instrument's close when the outlook was asked for.
    pub price: String,
    /// The trading day that close belongs to.
    pub price_date: String,
    /// The currency of [`Self::price`].
    pub currency: String,
    /// The benchmark the odds were measured against.
    pub benchmark_instrument_id: i64,
    /// The benchmark's name at read time.
    pub benchmark_name: String,
    /// The benchmark's close when the outlook was asked for.
    pub benchmark_price: String,
    /// The trading day that close belongs to.
    pub benchmark_price_date: String,
    /// The currency of [`Self::benchmark_price`].
    pub benchmark_currency: String,
    /// The stand-in index the data odds rested on, when a horizon used one.
    pub stand_in_symbol: Option<String>,
    /// When the outlook was asked for, as RFC 3339 UTC text.
    pub asked_at: String,
    /// The local civil date the outlook was asked on, YYYY-MM-DD.
    pub asked_on: String,
    /// The model that wrote the outlook.
    pub model: String,
    /// The three event probabilities, in horizon order.
    pub horizons: Vec<Horizon>,
}

/// An outlook to store.
#[derive(Debug, Clone, PartialEq)]
pub struct NewOutlook {
    /// The portfolio the outlook is written for.
    pub portfolio_id: i64,
    /// The instrument the outlook is about.
    pub instrument_id: i64,
    /// Who asked.
    pub user_id: Option<i64>,
    /// The risks the model named.
    pub risks: Vec<String>,
    /// The bull scenario.
    pub bull: String,
    /// The base scenario.
    pub base: String,
    /// The bear scenario.
    pub bear: String,
    /// The instrument's close.
    pub price: String,
    /// The trading day that close belongs to.
    pub price_date: String,
    /// The currency of [`Self::price`].
    pub currency: String,
    /// The benchmark the odds were measured against.
    pub benchmark_instrument_id: i64,
    /// The benchmark's close.
    pub benchmark_price: String,
    /// The trading day that close belongs to.
    pub benchmark_price_date: String,
    /// The currency of [`Self::benchmark_price`].
    pub benchmark_currency: String,
    /// The stand-in index the data odds rested on, when a horizon used one.
    pub stand_in_symbol: Option<String>,
    /// When the outlook was asked for, as RFC 3339 UTC text.
    pub asked_at: String,
    /// The local civil date the outlook was asked on, YYYY-MM-DD.
    pub asked_on: String,
    /// The model that wrote the outlook.
    pub model: String,
    /// The three event probabilities.
    pub horizons: Vec<Horizon>,
}

#[derive(Debug, sqlx::FromRow)]
struct OutlookRow {
    id: i64,
    portfolio_id: i64,
    instrument_id: i64,
    instrument_name: String,
    user_id: Option<i64>,
    risks: String,
    bull: String,
    base: String,
    bear: String,
    price: String,
    price_date: String,
    currency: String,
    benchmark_instrument_id: i64,
    benchmark_name: String,
    benchmark_price: String,
    benchmark_price_date: String,
    benchmark_currency: String,
    stand_in_symbol: Option<String>,
    asked_at: String,
    asked_on: String,
    model: String,
}

/// The outlook select with its filter appended, kept static so sqlx audits it.
macro_rules! select {
    ($tail:literal) => {
        concat!(
            "SELECT o.id, o.portfolio_id, o.instrument_id, i.name AS instrument_name, ",
            "o.user_id, o.risks, o.bull, o.base, o.bear, o.price, o.price_date, ",
            "o.currency, o.benchmark_instrument_id, b.name AS benchmark_name, ",
            "o.benchmark_price, o.benchmark_price_date, o.benchmark_currency, ",
            "o.stand_in_symbol, o.asked_at, o.asked_on, o.model ",
            "FROM outlooks o ",
            "JOIN instruments i ON i.id = o.instrument_id ",
            "JOIN instruments b ON b.id = o.benchmark_instrument_id ",
            $tail
        )
    };
}

const SELECT_BY_ID: &str = select!("WHERE o.id = ?");
const SELECT_LATEST: &str = select!(
    "WHERE o.portfolio_id = ? AND o.instrument_id = ? ORDER BY o.asked_at DESC, o.id DESC LIMIT 1"
);
const SELECT_DAY: &str =
    select!("WHERE o.portfolio_id = ? AND o.instrument_id = ? AND o.asked_on = ?");

/// Stores `outlook`; `None` when the instrument already has one asked for on
/// the same local day, so the day slot holds even when two requests race.
pub async fn insert(
    pool: &SqlitePool,
    outlook: &NewOutlook,
) -> Result<Option<Outlook>, sqlx::Error> {
    let risks = serde_json::to_string(&outlook.risks)
        .map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    let mut transaction = pool.begin().await?;
    let id: Option<i64> = sqlx::query_scalar(
        "INSERT INTO outlooks
            (portfolio_id, instrument_id, user_id, risks, bull, base, bear, price,
             price_date, currency, benchmark_instrument_id, benchmark_price,
             benchmark_price_date, benchmark_currency, stand_in_symbol, asked_at,
             asked_on, model)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (portfolio_id, instrument_id, asked_on) DO NOTHING
         RETURNING id",
    )
    .bind(outlook.portfolio_id)
    .bind(outlook.instrument_id)
    .bind(outlook.user_id)
    .bind(&risks)
    .bind(&outlook.bull)
    .bind(&outlook.base)
    .bind(&outlook.bear)
    .bind(&outlook.price)
    .bind(&outlook.price_date)
    .bind(&outlook.currency)
    .bind(outlook.benchmark_instrument_id)
    .bind(&outlook.benchmark_price)
    .bind(&outlook.benchmark_price_date)
    .bind(&outlook.benchmark_currency)
    .bind(&outlook.stand_in_symbol)
    .bind(&outlook.asked_at)
    .bind(&outlook.asked_on)
    .bind(&outlook.model)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(id) = id else {
        transaction.rollback().await?;
        return Ok(None);
    };
    for horizon in &outlook.horizons {
        sqlx::query(
            "INSERT INTO outlook_horizons
                (outlook_id, years, periods, positive_percent, beat_percent,
                 beat_periods, fell_percent, best_percent, median_percent,
                 worst_percent, source, stand_in_symbol, positive,
                 beats_benchmark, falls_20)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(horizon.years)
        .bind(i64::try_from(horizon.periods).unwrap_or(i64::MAX))
        .bind(&horizon.positive_percent)
        .bind(&horizon.beat_percent)
        .bind(
            horizon
                .beat_periods
                .map(|periods| i64::try_from(periods).unwrap_or(i64::MAX)),
        )
        .bind(&horizon.fell_percent)
        .bind(&horizon.best_percent)
        .bind(&horizon.median_percent)
        .bind(&horizon.worst_percent)
        .bind(&horizon.source)
        .bind(&horizon.stand_in_symbol)
        .bind(horizon.positive)
        .bind(horizon.beats_benchmark)
        .bind(horizon.falls_20)
        .execute(&mut *transaction)
        .await?;
    }
    transaction.commit().await?;
    let row: OutlookRow = sqlx::query_as(SELECT_BY_ID)
        .bind(id)
        .fetch_one(pool)
        .await?;
    let horizons = horizons(pool, id).await?;
    row.into_outlook(horizons).map(Some)
}

/// The instrument's newest outlook in `portfolio_id`, if any.
pub async fn latest(
    pool: &SqlitePool,
    portfolio_id: i64,
    instrument_id: i64,
) -> Result<Option<Outlook>, sqlx::Error> {
    let row: Option<OutlookRow> = sqlx::query_as(SELECT_LATEST)
        .bind(portfolio_id)
        .bind(instrument_id)
        .fetch_optional(pool)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let horizons = horizons(pool, row.id).await?;
    row.into_outlook(horizons).map(Some)
}

/// The outlook `instrument_id` already has on `asked_on`, if any.
pub async fn on_day(
    pool: &SqlitePool,
    portfolio_id: i64,
    instrument_id: i64,
    asked_on: &str,
) -> Result<Option<Outlook>, sqlx::Error> {
    let row: Option<OutlookRow> = sqlx::query_as(SELECT_DAY)
        .bind(portfolio_id)
        .bind(instrument_id)
        .bind(asked_on)
        .fetch_optional(pool)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let horizons = horizons(pool, row.id).await?;
    row.into_outlook(horizons).map(Some)
}

async fn horizons(pool: &SqlitePool, outlook_id: i64) -> Result<Vec<Horizon>, sqlx::Error> {
    let rows: Vec<HorizonRow> = sqlx::query_as(
        "SELECT years, periods, positive_percent, beat_percent, beat_periods, \
         fell_percent, best_percent, median_percent, worst_percent, source, \
         stand_in_symbol, positive, beats_benchmark, falls_20 \
         FROM outlook_horizons WHERE outlook_id = ? ORDER BY years",
    )
    .bind(outlook_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(HorizonRow::into_horizon).collect())
}

#[derive(Debug, sqlx::FromRow)]
struct HorizonRow {
    years: i64,
    periods: i64,
    positive_percent: String,
    beat_percent: Option<String>,
    beat_periods: Option<i64>,
    fell_percent: String,
    best_percent: Option<String>,
    median_percent: Option<String>,
    worst_percent: Option<String>,
    source: String,
    stand_in_symbol: Option<String>,
    positive: f64,
    beats_benchmark: f64,
    falls_20: f64,
}

impl HorizonRow {
    fn into_horizon(self) -> Horizon {
        Horizon {
            years: self.years,
            periods: usize::try_from(self.periods).unwrap_or(0),
            positive_percent: self.positive_percent,
            beat_percent: self.beat_percent,
            beat_periods: self
                .beat_periods
                .and_then(|periods| usize::try_from(periods).ok()),
            fell_percent: self.fell_percent,
            best_percent: self.best_percent,
            median_percent: self.median_percent,
            worst_percent: self.worst_percent,
            source: self.source,
            stand_in_symbol: self.stand_in_symbol,
            positive: self.positive,
            beats_benchmark: self.beats_benchmark,
            falls_20: self.falls_20,
        }
    }
}

impl OutlookRow {
    fn into_outlook(self, horizons: Vec<Horizon>) -> Result<Outlook, sqlx::Error> {
        let risks = serde_json::from_str(&self.risks).map_err(|error| {
            sqlx::Error::Protocol(format!("a stored risk list is unreadable: {error}"))
        })?;
        Ok(Outlook {
            id: self.id,
            portfolio_id: self.portfolio_id,
            instrument_id: self.instrument_id,
            instrument_name: self.instrument_name,
            user_id: self.user_id,
            risks,
            bull: self.bull,
            base: self.base,
            bear: self.bear,
            price: self.price,
            price_date: self.price_date,
            currency: self.currency,
            benchmark_instrument_id: self.benchmark_instrument_id,
            benchmark_name: self.benchmark_name,
            benchmark_price: self.benchmark_price,
            benchmark_price_date: self.benchmark_price_date,
            benchmark_currency: self.benchmark_currency,
            stand_in_symbol: self.stand_in_symbol,
            asked_at: self.asked_at,
            asked_on: self.asked_on,
            model: self.model,
            horizons,
        })
    }
}
