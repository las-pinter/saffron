//! Scoring a stored outlook: once a horizon passes, what happened decides the
//! three events, and the model's Brier numbers stand beside the data odds'.

use jiff::{Span, civil::Date};
use rust_decimal::Decimal;
use saffron_core::performance::Close;
use saffron_db::{
    decimal,
    outlooks::{Horizon, Outlook},
    portfolios::Portfolio,
    prices::{self},
};
use serde::{Deserialize, Serialize};

use crate::{calls::score, error::ApiResult, fx_window::FxWindow, state::AppState};

/// One forecast's Brier numbers for the three events, each rounded to four
/// decimals; zero is a perfect score.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BrierView {
    /// The return was above zero.
    pub positive: f64,
    /// The instrument beat the benchmark.
    pub beats_benchmark: f64,
    /// It fell twenty percent or more inside the horizon.
    pub falls_20: f64,
}

/// A passed horizon, scored against what happened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HorizonScoreView {
    /// The trading day the score was taken from.
    pub as_of: String,
    /// The instrument's return over the horizon, in percent.
    pub instrument_percent: String,
    /// The benchmark's return over the horizon, in percent.
    pub benchmark_percent: String,
    /// The model's own forecast scored.
    pub ai: BrierView,
    /// The data odds scored beside it, when the prompt carried them.
    pub data: Option<BrierView>,
}

/// The score of each horizon, in order; `None` while a horizon has not passed
/// or no close is near its end.
pub(crate) async fn scored(
    state: &AppState,
    portfolio: &Portfolio,
    outlook: &Outlook,
    today: Date,
) -> ApiResult<Vec<Option<HorizonScoreView>>> {
    let unscored = || vec![None; outlook.horizons.len()];
    let Ok(anchor) = outlook.price_date.parse::<Date>() else {
        tracing::warn!(
            outlook = outlook.id,
            "a stored outlook has an unreadable price date"
        );
        return Ok(unscored());
    };
    let Ok(benchmark_anchor) = outlook.benchmark_price_date.parse::<Date>() else {
        tracing::warn!(
            outlook = outlook.id,
            "a stored outlook has an unreadable benchmark date"
        );
        return Ok(unscored());
    };
    if today <= anchor {
        return Ok(unscored());
    }
    // A horizon with no anniversary behind today cannot score, so the price
    // and FX reads are skipped entirely.
    let passes = outlook.horizons.iter().any(|horizon| {
        anchor
            .checked_add(Span::new().years(horizon.years))
            .is_ok_and(|target| target <= today)
    });
    if !passes {
        return Ok(unscored());
    }
    let from = anchor.min(benchmark_anchor);
    let window = FxWindow::between(state, from, today, &portfolio.base_currency).await?;
    let (instrument_points, benchmark_points) = tokio::try_join!(
        prices::history(&state.pool, outlook.instrument_id, anchor),
        prices::history(
            &state.pool,
            outlook.benchmark_instrument_id,
            benchmark_anchor
        ),
    )?;
    let instrument_points = window.closes(&instrument_points);
    let benchmark_points = window.closes(&benchmark_points);
    let Some(instrument_start) = value(&window, anchor, &outlook.price, &outlook.currency) else {
        tracing::warn!(
            outlook = outlook.id,
            "the stored instrument price or its rate is unreadable"
        );
        return Ok(unscored());
    };
    let Some(benchmark_start) = value(
        &window,
        benchmark_anchor,
        &outlook.benchmark_price,
        &outlook.benchmark_currency,
    ) else {
        tracing::warn!(
            outlook = outlook.id,
            "the stored benchmark price or its rate is unreadable"
        );
        return Ok(unscored());
    };
    let floor = instrument_start * Decimal::from(100 - saffron_core::odds::FALL_FROM_START_PERCENT)
        / Decimal::from(100u32);
    let context = Context {
        outlook: outlook.id,
        anchor,
        today,
        instrument_start,
        benchmark_start,
        floor,
        instrument_points: &instrument_points,
        benchmark_points: &benchmark_points,
    };
    Ok(outlook
        .horizons
        .iter()
        .map(|horizon| context.score(horizon))
        .collect())
}

/// What every horizon of one outlook is scored from.
struct Context<'a> {
    /// The outlook's id, for a warning about its stored values.
    outlook: i64,
    /// The trading day the instrument's price belongs to.
    anchor: Date,
    /// The local day the score is read on.
    today: Date,
    /// The instrument's close at the anchor, in the base currency.
    instrument_start: Decimal,
    /// The benchmark's close at its own anchor, in the base currency.
    benchmark_start: Decimal,
    /// The close that counts as a twenty percent fall from the start.
    floor: Decimal,
    /// The instrument's closes, in the base currency.
    instrument_points: &'a [Close],
    /// The benchmark's closes, in the base currency.
    benchmark_points: &'a [Close],
}

impl Context<'_> {
    /// `horizon` scored, or `None` while it has not passed or no close is near
    /// its end.
    fn score(&self, horizon: &Horizon) -> Option<HorizonScoreView> {
        let target = self
            .anchor
            .checked_add(Span::new().years(horizon.years))
            .ok()?;
        if target > self.today {
            return None;
        }
        let end_instrument = score::close_at(self.instrument_points, target)?;
        let end_benchmark = score::close_at(self.benchmark_points, target)?;
        let instrument_percent = score::percent(end_instrument.value, self.instrument_start)?;
        let benchmark_percent = score::percent(end_benchmark.value, self.benchmark_start)?;
        let positive = instrument_percent > Decimal::ZERO;
        let beats = instrument_percent > benchmark_percent;
        let falls = self.instrument_points.iter().any(|point| {
            point.date > self.anchor
                && point.date <= end_instrument.date
                && point.value <= self.floor
        });
        Some(HorizonScoreView {
            as_of: end_instrument.date.to_string(),
            instrument_percent: decimal::to_text(instrument_percent.round_dp(2)),
            benchmark_percent: decimal::to_text(benchmark_percent.round_dp(2)),
            ai: brier(
                horizon.positive,
                horizon.beats_benchmark,
                horizon.falls_20,
                positive,
                beats,
                falls,
            ),
            data: data_brier(self.outlook, horizon, positive, beats, falls),
        })
    }
}

/// A stored decimal in the base currency on `date`.
fn value(window: &FxWindow, date: Date, amount: &str, currency: &str) -> Option<Decimal> {
    let amount: Decimal = amount.parse().ok()?;
    window.value(date, amount, currency)
}

/// The stored data odds scored, when the prompt carried them.
fn data_brier(
    outlook: i64,
    horizon: &Horizon,
    positive: bool,
    beats: bool,
    falls: bool,
) -> Option<BrierView> {
    if horizon.periods == 0 {
        return None;
    }
    let Some(positive_percent) = chance(&horizon.positive_percent) else {
        tracing::warn!(
            outlook,
            years = horizon.years,
            "a stored odds percent is unreadable"
        );
        return None;
    };
    let beat_percent = horizon.beat_percent.as_deref().and_then(chance)?;
    let Some(fell_percent) = chance(&horizon.fell_percent) else {
        tracing::warn!(
            outlook,
            years = horizon.years,
            "a stored odds percent is unreadable"
        );
        return None;
    };
    Some(brier(
        positive_percent,
        beat_percent,
        fell_percent,
        positive,
        beats,
        falls,
    ))
}

/// A stored percent as a 0..1 chance.
fn chance(text: &str) -> Option<f64> {
    Some(text.parse::<f64>().ok()? / 100.0)
}

/// The Brier score of one forecast against the outcomes: the squared distance
/// from a chance to 1 when the event happened, to 0 when it did not.
fn brier(
    positive: f64,
    beats_benchmark: f64,
    falls_20: f64,
    happened_positive: bool,
    happened_beat: bool,
    happened_falls: bool,
) -> BrierView {
    BrierView {
        positive: term(positive, happened_positive),
        beats_benchmark: term(beats_benchmark, happened_beat),
        falls_20: term(falls_20, happened_falls),
    }
}

/// One event's Brier term, rounded to four decimals so a shown score is stable.
fn term(chance: f64, happened: bool) -> f64 {
    let difference = chance - if happened { 1.0 } else { 0.0 };
    ((difference * difference) * 10_000.0).round() / 10_000.0
}
