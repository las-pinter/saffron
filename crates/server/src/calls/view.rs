//! The call and track-record shapes the API returns.

use rust_decimal::Decimal;
use saffron_db::{calls, decimal};
use serde::{Deserialize, Serialize};

use super::score::{Band, Score};

/// A call as the API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallView {
    /// Row id.
    pub id: i64,
    /// The instrument called.
    pub instrument_id: i64,
    /// Its name.
    pub instrument_name: String,
    /// `buy`, `hold`, or `sell`.
    pub direction: String,
    /// `low`, `medium`, or `high`.
    pub confidence: String,
    /// The reasons the model gave.
    pub reasons: Vec<String>,
    /// What would prove it wrong.
    pub invalidation: String,
    /// The data items the model used.
    pub data_used: Vec<String>,
    /// The instrument's close when the call was made.
    pub price: String,
    /// The trading day that close belongs to.
    pub price_date: String,
    /// The currency of [`Self::price`].
    pub currency: String,
    /// The benchmark the call is scored against.
    pub benchmark_instrument_id: i64,
    /// The benchmark's name.
    pub benchmark_name: String,
    /// The benchmark's close when the call was made.
    pub benchmark_price: String,
    /// The trading day that close belongs to.
    pub benchmark_price_date: String,
    /// When the call was made, as RFC 3339 UTC.
    pub called_at: String,
    /// The model that made it.
    pub model: String,
    /// The horizons that have passed and scored.
    pub scores: Vec<ScoreView>,
}

impl CallView {
    pub(super) fn of(call: calls::Call, scores: &[Score]) -> Self {
        Self {
            id: call.id,
            instrument_id: call.instrument_id,
            instrument_name: call.instrument_name,
            direction: call.direction.as_str().to_owned(),
            confidence: call.confidence.as_str().to_owned(),
            reasons: call.reasons,
            invalidation: call.invalidation,
            data_used: call.data_used,
            price: call.price,
            price_date: call.price_date,
            currency: call.currency,
            benchmark_instrument_id: call.benchmark_instrument_id,
            benchmark_name: call.benchmark_name,
            benchmark_price: call.benchmark_price,
            benchmark_price_date: call.benchmark_price_date,
            called_at: call.called_at,
            model: call.model,
            scores: scores.iter().map(ScoreView::of).collect(),
        }
    }
}

/// One scored horizon as the API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreView {
    /// The horizon in months.
    pub months: i64,
    /// The instrument's return, in percent.
    pub instrument_percent: String,
    /// The benchmark's return, in percent.
    pub benchmark_percent: String,
    /// Instrument minus benchmark, in points.
    pub difference: String,
    /// Whether the call was right.
    pub correct: bool,
    /// The trading day the score was taken from.
    pub as_of: String,
}

impl ScoreView {
    fn of(score: &Score) -> Self {
        Self {
            months: score.months,
            instrument_percent: decimal::to_text(score.instrument_percent),
            benchmark_percent: decimal::to_text(score.benchmark_percent),
            difference: decimal::to_text(score.difference),
            correct: score.correct,
            as_of: score.as_of.to_string(),
        }
    }
}

/// The track record: the calls and the calibration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackView {
    /// The calls, newest first.
    pub calls: Vec<CallView>,
    /// The hit rate per confidence band.
    pub calibration: Vec<BandView>,
}

/// The hit rate of one confidence band.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BandView {
    /// `low`, `medium`, or `high`.
    pub confidence: String,
    /// Scored horizons in the band.
    pub scored: usize,
    /// Horizons the band got right.
    pub correct: usize,
    /// The hit rate in percent, when anything was scored.
    pub hit_percent: Option<String>,
}

impl BandView {
    pub(super) fn of(band: Band) -> Self {
        let hit_percent = (band.scored > 0).then(|| {
            decimal::to_text(
                (Decimal::from(band.correct) / Decimal::from(band.scored) * Decimal::from(100))
                    .round_dp(1),
            )
        });
        Self {
            confidence: band.confidence.as_str().to_owned(),
            scored: band.scored,
            correct: band.correct,
            hit_percent,
        }
    }
}
