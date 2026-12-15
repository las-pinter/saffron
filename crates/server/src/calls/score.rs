//! The track record: a call scored at 1, 3, and 12 months against the frozen
//! benchmark, and the hit rate per confidence band.

use jiff::{ToSpan, civil::Date};
use rust_decimal::Decimal;
use saffron_core::performance::Close;
use saffron_db::{
    calls::{Call, Direction},
    news_analysis::Confidence,
    prices::Price,
};

/// The horizons a call is scored at, in months.
pub const HORIZONS: [i64; 3] = [1, 3, 12];
/// How far from the benchmark a hold may drift and still be right, in points.
pub const HOLD_BAND: i64 = 2;
/// How old the nearest price may be for a horizon to count.
const STALE_DAYS: i64 = 7;
/// The confidence bands, weakest first.
pub const BANDS: [Confidence; 3] = [Confidence::Low, Confidence::Medium, Confidence::High];

/// The two prices a call is measured from, already in one currency.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Base {
    /// The instrument's close when the call was made.
    pub instrument: Decimal,
    /// The benchmark's close when the call was made.
    pub benchmark: Decimal,
}

/// One scored horizon of a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Score {
    /// The horizon in months.
    pub months: i64,
    /// The instrument's return over the horizon, in percent.
    pub instrument_percent: Decimal,
    /// The benchmark's return over the horizon, in percent.
    pub benchmark_percent: Decimal,
    /// Instrument minus benchmark, in points.
    pub difference: Decimal,
    /// Whether the call got the horizon right.
    pub correct: bool,
    /// The trading day the score was taken from.
    pub as_of: Date,
}

/// The hit rate of one confidence band over every scored horizon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Band {
    /// The band.
    pub confidence: Confidence,
    /// Scored horizons in the band.
    pub scored: usize,
    /// Horizons the band got right.
    pub correct: usize,
}

/// The horizons of `call` that have passed and can be scored from the stored
/// prices, oldest horizon first. The instrument's price day anchors them, so a
/// stale price is measured from the day it was actually valid.
#[must_use]
pub fn scores(
    call: &Call,
    base: Base,
    instrument: &[Price],
    benchmark: &[Price],
    today: Date,
) -> Vec<Score> {
    let Ok(from) = call.price_date.parse::<Date>() else {
        tracing::warn!(call = call.id, "a stored call has an unreadable price date");
        return Vec::new();
    };
    HORIZONS
        .iter()
        .filter_map(|&months| {
            let target = from.checked_add(months.months()).ok()?;
            if target > today {
                return None;
            }
            let instrument = point_at(instrument, target)?;
            let benchmark = point_at(benchmark, target)?;
            let instrument_raw = percent(instrument.close, base.instrument)?;
            let benchmark_raw = percent(benchmark.close, base.benchmark)?;
            // The verdict uses the raw values; only the shown numbers round.
            let correct = match call.direction {
                Direction::Buy => instrument_raw > benchmark_raw,
                Direction::Sell => instrument_raw < benchmark_raw,
                Direction::Hold => {
                    (instrument_raw - benchmark_raw).abs() <= Decimal::from(HOLD_BAND)
                }
            };
            let instrument_percent = instrument_raw.round_dp(2);
            let benchmark_percent = benchmark_raw.round_dp(2);
            Some(Score {
                months,
                instrument_percent,
                benchmark_percent,
                difference: (instrument_raw - benchmark_raw).round_dp(2),
                correct,
                as_of: instrument.date,
            })
        })
        .collect()
}

/// The hit rate of every confidence band over `calls` and their scores.
#[must_use]
pub fn calibration(calls: &[(Call, Vec<Score>)]) -> Vec<Band> {
    BANDS
        .iter()
        .map(|&confidence| {
            let mut band = Band {
                confidence,
                scored: 0,
                correct: 0,
            };
            for (call, scores) in calls {
                if call.confidence != confidence {
                    continue;
                }
                for score in scores {
                    band.scored += 1;
                    band.correct += usize::from(score.correct);
                }
            }
            band
        })
        .collect()
}

/// The nearest item whose date is on or before `target`, at most
/// [`STALE_DAYS`] old.
fn nearest<T>(points: &[T], target: Date, date: impl Fn(&T) -> Date) -> Option<&T> {
    let floor = target.checked_sub(STALE_DAYS.days()).ok()?;
    points.iter().rev().find(|item| {
        let day = date(item);
        day <= target && day >= floor
    })
}

/// The nearest price on or before `target`, at most [`STALE_DAYS`] old.
pub(super) fn point_at(points: &[Price], target: Date) -> Option<&Price> {
    nearest(points, target, |point| point.date)
}

/// The nearest base-currency close on or before `target`, at most
/// [`STALE_DAYS`] old.
pub(crate) fn close_at(points: &[Close], target: Date) -> Option<&Close> {
    nearest(points, target, |point| point.date)
}

/// `close` against `base` in percent, unrounded.
pub(crate) fn percent(close: Decimal, base: Decimal) -> Option<Decimal> {
    if base.is_zero() {
        return None;
    }
    Some((close / base - Decimal::ONE) * Decimal::from(100))
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;
    use rust_decimal::Decimal;

    fn decimal_of(text: &str) -> Decimal {
        Decimal::from_str(text).expect("decimal")
    }

    fn call(direction: Direction, confidence: Confidence) -> Call {
        Call {
            id: 1,
            portfolio_id: 1,
            instrument_id: 10,
            instrument_name: "Nokia".to_owned(),
            user_id: Some(1),
            direction,
            confidence,
            reasons: vec!["test".to_owned()],
            invalidation: "test".to_owned(),
            data_used: vec!["prices".to_owned()],
            price: "100".to_owned(),
            price_date: "2026-01-02".to_owned(),
            currency: "EUR".to_owned(),
            benchmark_instrument_id: 20,
            benchmark_name: "World".to_owned(),
            benchmark_price: "100".to_owned(),
            benchmark_price_date: "2026-01-02".to_owned(),
            benchmark_currency: "EUR".to_owned(),
            called_at: "2026-01-02T09:00:00Z".to_owned(),
            called_on: "2026-01-02".to_owned(),
            model: "test".to_owned(),
        }
    }

    fn price(instrument_id: i64, date: &str, close: &str) -> Price {
        let at = "2026-01-02T09:00:00Z".parse().expect("timestamp");
        Price {
            instrument_id,
            date: date.parse().expect("date"),
            close: decimal_of(close),
            currency: "EUR".to_owned(),
            source: saffron_db::prices::MANUAL.to_owned(),
            as_of: at,
            checked_at: at,
        }
    }

    fn today() -> Date {
        "2027-01-02".parse().expect("date")
    }

    fn base() -> Base {
        Base {
            instrument: Decimal::from(100),
            benchmark: Decimal::from(100),
        }
    }

    #[test]
    fn a_buy_that_beats_the_benchmark_is_right() {
        let call = call(Direction::Buy, Confidence::High);
        let instrument = [price(10, "2026-02-02", "110")];
        let benchmark = [price(20, "2026-02-02", "102")];

        let scores = scores(&call, base(), &instrument, &benchmark, today());

        assert_eq!(scores.len(), 1, "{scores:?}");
        assert!(scores[0].correct, "{scores:?}");
        assert_eq!(scores[0].difference, Decimal::from(8));
    }

    #[test]
    fn a_sell_that_lags_the_benchmark_is_right() {
        let call = call(Direction::Sell, Confidence::Medium);
        let instrument = [price(10, "2026-04-02", "95")];
        let benchmark = [price(20, "2026-04-02", "103")];

        let scores = scores(&call, base(), &instrument, &benchmark, today());

        assert_eq!(scores.len(), 1, "{scores:?}");
        assert!(scores[0].correct, "{scores:?}");
    }

    #[test]
    fn a_hold_within_the_band_is_right() {
        let call = call(Direction::Hold, Confidence::Low);
        let instrument = [price(10, "2026-02-02", "101")];
        let benchmark = [price(20, "2026-02-02", "100")];

        let scores = scores(&call, base(), &instrument, &benchmark, today());

        assert_eq!(scores.len(), 1, "{scores:?}");
        assert!(scores[0].correct, "{scores:?}");
    }

    #[test]
    fn a_hold_outside_the_band_is_wrong() {
        let call = call(Direction::Hold, Confidence::Low);
        let instrument = [price(10, "2026-02-02", "104")];
        let benchmark = [price(20, "2026-02-02", "100")];

        let scores = scores(&call, base(), &instrument, &benchmark, today());

        assert_eq!(scores.len(), 1, "{scores:?}");
        assert!(!scores[0].correct, "{scores:?}");
    }

    #[test]
    fn a_hold_just_outside_the_band_is_wrong() {
        let call = call(Direction::Hold, Confidence::Low);
        // 2.004 points: it rounds to 2.00, but the verdict must use the raw value.
        let instrument = [price(10, "2026-02-02", "1020.04")];
        let benchmark = [price(20, "2026-02-02", "1000")];
        let thousand = Base {
            instrument: Decimal::from(1000),
            benchmark: Decimal::from(1000),
        };

        let scores = scores(&call, thousand, &instrument, &benchmark, today());

        assert_eq!(scores.len(), 1, "{scores:?}");
        assert!(!scores[0].correct, "{scores:?}");
    }

    #[test]
    fn a_horizon_that_has_not_passed_is_not_scored() {
        let call = call(Direction::Buy, Confidence::High);
        let instrument = [price(10, "2026-02-02", "110")];
        let benchmark = [price(20, "2026-02-02", "102")];

        let scores = scores(
            &call,
            base(),
            &instrument,
            &benchmark,
            "2026-01-20".parse().expect("date"),
        );

        assert_eq!(scores.len(), 0);
    }

    #[test]
    fn the_price_day_anchors_the_horizons() {
        let mut call = call(Direction::Buy, Confidence::High);
        // The call was asked for much later than the price it saw, as with a
        // stale instrument: the horizon runs from the price day.
        call.called_on = "2026-03-01".to_owned();
        call.called_at = "2026-03-01T09:00:00Z".to_owned();
        let instrument = [price(10, "2026-02-02", "110")];
        let benchmark = [price(20, "2026-02-02", "102")];

        let scores = scores(&call, base(), &instrument, &benchmark, today());

        assert_eq!(scores.len(), 1, "{scores:?}");
        assert_eq!(scores[0].months, 1, "{scores:?}");
    }

    #[test]
    fn a_stale_price_does_not_score_a_horizon() {
        let call = call(Direction::Buy, Confidence::High);
        let instrument = [price(10, "2026-01-20", "110")];
        let benchmark = [price(20, "2026-02-02", "102")];

        let scores = scores(&call, base(), &instrument, &benchmark, today());

        assert_eq!(scores.len(), 0, "{scores:?}");
    }

    #[test]
    fn all_three_horizons_score_when_they_passed() {
        let call = call(Direction::Buy, Confidence::High);
        let instrument = [
            price(10, "2026-02-02", "110"),
            price(10, "2026-04-02", "110"),
            price(10, "2027-01-02", "110"),
        ];
        let benchmark = [
            price(20, "2026-02-02", "102"),
            price(20, "2026-04-02", "102"),
            price(20, "2027-01-02", "102"),
        ];

        let scores = scores(&call, base(), &instrument, &benchmark, today());

        assert_eq!(
            scores.iter().map(|score| score.months).collect::<Vec<_>>(),
            [1, 3, 12]
        );
    }

    #[test]
    fn calibration_counts_each_band() {
        let mut high = call(Direction::Buy, Confidence::High);
        high.id = 1;
        let mut low = call(Direction::Buy, Confidence::Low);
        low.id = 2;
        let hit = Score {
            months: 1,
            instrument_percent: Decimal::from(8),
            benchmark_percent: Decimal::ZERO,
            difference: Decimal::from(8),
            correct: true,
            as_of: "2026-02-02".parse().expect("date"),
        };
        let miss = Score {
            correct: false,
            ..hit.clone()
        };

        let bands = calibration(&[(high, vec![hit.clone(), hit]), (low, vec![miss])]);

        assert_eq!(
            bands,
            [
                Band {
                    confidence: Confidence::Low,
                    scored: 1,
                    correct: 0
                },
                Band {
                    confidence: Confidence::Medium,
                    scored: 0,
                    correct: 0
                },
                Band {
                    confidence: Confidence::High,
                    scored: 2,
                    correct: 2
                },
            ]
        );
    }
}
