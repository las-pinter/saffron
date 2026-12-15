//! Rolling-period odds over stored daily closes.
//!
//! For each horizon every past period of that length is measured: the share
//! ending above its start, the share beating the benchmark, the share falling
//! twenty percent or more below its start at some point inside, and the best,
//! median, and worst return. A period starts on every stored close and ends on
//! the first close on or after its calendar anniversary: it never ends before
//! the anniversary, and a weekend or holiday boundary still measures the full
//! period. A horizon with no complete period reports zero periods: the history
//! is too short.
//!
//! Odds measure price return. Shares and returns are percents rounded to four
//! decimals, the convention the performance figures use.

use std::collections::{BTreeMap, VecDeque};

use jiff::{Span, civil::Date};
use rust_decimal::Decimal;

use crate::performance::Close;

/// The horizons the outlook shows, in years.
pub const HORIZONS: [i64; 3] = [1, 3, 5];

/// How far below its start a close must be for its period to count as a fall.
pub const FALL_FROM_START_PERCENT: u32 = 20;

/// A share over a set of measured periods.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Share {
    /// The share, in percent, rounded to four decimals.
    pub percent: Decimal,
    /// How many periods the share was measured over.
    pub periods: usize,
}

/// What one horizon's measured periods say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Odds {
    /// The horizon, in years.
    pub years: i64,
    /// How many complete periods the series covers.
    pub periods: usize,
    /// The share of periods ending above their start, in percent.
    pub positive_percent: Decimal,
    /// The share beating the benchmark, when any period has a benchmark close
    /// on both edges.
    pub beat: Option<Share>,
    /// The share of periods that fell twenty percent or more inside, in
    /// percent.
    pub fell_percent: Decimal,
    /// The best, median, and worst period return, in percent.
    pub best_percent: Option<Decimal>,
    /// The median period return, in percent.
    pub median_percent: Option<Decimal>,
    /// The worst period return, in percent.
    pub worst_percent: Option<Decimal>,
}

impl Odds {
    /// Whether the series covers at least one complete period.
    #[must_use]
    pub fn has_history(&self) -> bool {
        self.periods > 0
    }
}

/// Measures the three outlook horizons over `series`, with an optional
/// benchmark series.
#[must_use]
pub fn horizons(series: &[Close], benchmark: Option<&[Close]>) -> [Odds; 3] {
    std::array::from_fn(|index| rolling(series, benchmark, HORIZONS[index]))
}

/// Measures `years`-long periods over `series`, with an optional benchmark.
///
/// `series` must be sorted by date with one close per day; duplicate dates are
/// a caller error. `years` must be positive. Overlapping periods are expected:
/// these are rolling periods, and every stored close starts one.
#[must_use]
pub fn rolling(series: &[Close], benchmark: Option<&[Close]>, years: i64) -> Odds {
    debug_assert!(years > 0, "a horizon is at least one year");
    let dates: Vec<Date> = series.iter().map(|close| close.date).collect();
    let values: Vec<Decimal> = series.iter().map(|close| close.value).collect();
    let benchmark: Option<BTreeMap<Date, Decimal>> = benchmark.map(|closes| {
        closes
            .iter()
            .map(|close| (close.date, close.value))
            .collect()
    });

    let mut returns = Vec::new();
    let mut positive = 0usize;
    let mut fell = 0usize;
    let mut beat = 0usize;
    let mut beat_periods = 0usize;
    let mut periods = 0usize;

    // A monotonic deque holds the window's lowest close, so the fall check is
    // linear over the whole series rather than per period.
    let mut window: VecDeque<usize> = VecDeque::new();
    let mut next = 0usize;

    for (start, &date) in dates.iter().enumerate() {
        let Ok(anniversary) = date.checked_add(Span::new().years(years)) else {
            continue;
        };
        let end = dates.partition_point(|&candidate| candidate < anniversary);
        if end >= series.len() {
            // Later starts have later anniversaries, so no period can end.
            break;
        }
        let Some(change) = percent_change(values[start], values[end]) else {
            continue;
        };
        while next <= end {
            while window
                .back()
                .is_some_and(|&index| values[index] >= values[next])
            {
                window.pop_back();
            }
            window.push_back(next);
            next += 1;
        }
        while window.front().is_some_and(|&index| index < start) {
            window.pop_front();
        }
        let Some(&lowest) = window.front() else {
            continue;
        };

        periods += 1;
        if values[end] > values[start] {
            positive += 1;
        }
        let floor =
            values[start] * Decimal::from(100 - FALL_FROM_START_PERCENT) / Decimal::from(100);
        if values[lowest] <= floor {
            fell += 1;
        }
        if let Some(benchmark) = &benchmark
            && let (Some(&open), Some(&close)) =
                (benchmark.get(&dates[start]), benchmark.get(&dates[end]))
            && !open.is_zero()
        {
            beat_periods += 1;
            if values[end] * open > close * values[start] {
                beat += 1;
            }
        }
        returns.push(change);
    }

    let (best_percent, median_percent, worst_percent) = summary(&mut returns);
    Odds {
        years,
        periods,
        positive_percent: share(positive, periods),
        beat: (beat_periods > 0).then(|| Share {
            percent: share(beat, beat_periods),
            periods: beat_periods,
        }),
        fell_percent: share(fell, periods),
        best_percent,
        median_percent,
        worst_percent,
    }
}

/// The instrument's price change from `start` to `end`, in percent.
fn percent_change(start: Decimal, end: Decimal) -> Option<Decimal> {
    let ratio = end.checked_div(start)?;
    Some(((ratio - Decimal::ONE) * Decimal::from(100)).round_dp(4))
}

/// The best, median, and worst return of `returns`, which the caller may find
/// unsorted.
fn summary(returns: &mut [Decimal]) -> (Option<Decimal>, Option<Decimal>, Option<Decimal>) {
    if returns.is_empty() {
        return (None, None, None);
    }
    returns.sort();
    let middle = returns.len() / 2;
    let median = if returns.len().is_multiple_of(2) {
        ((returns[middle - 1] + returns[middle]) / Decimal::from(2)).round_dp(4)
    } else {
        returns[middle]
    };
    (
        Some(returns[returns.len() - 1]),
        Some(median),
        Some(returns[0]),
    )
}

/// `hits` out of `periods` as a percent rounded to four decimals.
fn share(hits: usize, periods: usize) -> Decimal {
    if periods == 0 {
        return Decimal::ZERO;
    }
    (Decimal::from(hits as u64) * Decimal::from(100u64) / Decimal::from(periods as u64)).round_dp(4)
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use rust_decimal::Decimal;

    use super::{HORIZONS, horizons, rolling};
    use crate::performance::Close;

    fn dec(text: &str) -> Decimal {
        text.parse().expect("a decimal")
    }

    fn series(points: &[(jiff::civil::Date, &str)]) -> Vec<Close> {
        points
            .iter()
            .map(|&(date, value)| Close {
                date,
                value: dec(value),
            })
            .collect()
    }

    /// Seven yearly closes, each ten percent above the last.
    fn rising() -> Vec<Close> {
        series(&[
            (date(2021, 1, 1), "100"),
            (date(2022, 1, 1), "110"),
            (date(2023, 1, 1), "121"),
            (date(2024, 1, 1), "133.1"),
            (date(2025, 1, 1), "146.41"),
            (date(2026, 1, 1), "161.051"),
            (date(2027, 1, 1), "177.1561"),
        ])
    }

    #[test]
    fn a_rising_series_is_positive_at_every_period() {
        let one = rolling(&rising(), None, 1);
        assert_eq!(one.periods, 6);
        assert_eq!(one.positive_percent, dec("100"));
        assert_eq!(one.fell_percent, dec("0"));
        assert_eq!(one.best_percent, Some(dec("10")));
        assert_eq!(one.median_percent, Some(dec("10")));
        assert_eq!(one.worst_percent, Some(dec("10")));

        let three = rolling(&rising(), None, 3);
        assert_eq!(three.periods, 4);
        assert_eq!(three.best_percent, Some(dec("33.1")));

        let five = rolling(&rising(), None, 5);
        assert_eq!(five.periods, 2);
        assert_eq!(five.best_percent, Some(dec("61.051")));
    }

    #[test]
    fn a_weekend_anniversary_ends_on_the_next_close() {
        // 2020-01-03 is a Friday; its anniversary, 2021-01-03, is a Sunday.
        let closes = series(&[(date(2020, 1, 3), "100"), (date(2021, 1, 4), "110")]);

        let odds = rolling(&closes, None, 1);

        assert_eq!(odds.periods, 1);
        assert_eq!(odds.best_percent, Some(dec("10")));
    }

    #[test]
    fn a_fall_inside_counts_even_when_the_period_ends_higher() {
        let closes = series(&[
            (date(2020, 1, 1), "100"),
            (date(2020, 6, 1), "75"),
            (date(2021, 1, 1), "105"),
        ]);

        let odds = rolling(&closes, None, 1);

        assert_eq!(odds.periods, 1);
        assert_eq!(odds.positive_percent, dec("100"));
        assert_eq!(odds.fell_percent, dec("100"));
        assert_eq!(odds.best_percent, Some(dec("5")));
    }

    #[test]
    fn a_low_before_the_period_start_does_not_count() {
        let closes = series(&[
            (date(2019, 6, 1), "50"),
            (date(2020, 1, 1), "100"),
            (date(2021, 1, 1), "105"),
            (date(2022, 1, 1), "110"),
        ]);

        let odds = rolling(&closes, None, 1);

        assert_eq!(odds.periods, 3);
        assert_eq!(
            odds.fell_percent,
            dec("0"),
            "the 2019 low is outside the 2020 and later windows"
        );
    }

    #[test]
    fn a_fall_at_exactly_twenty_percent_counts() {
        let closes = series(&[
            (date(2020, 1, 1), "100"),
            (date(2020, 6, 1), "80"),
            (date(2021, 1, 1), "100"),
        ]);

        assert_eq!(rolling(&closes, None, 1).fell_percent, dec("100"));
    }

    #[test]
    fn a_fall_just_under_twenty_percent_does_not_count() {
        let closes = series(&[
            (date(2020, 1, 1), "100"),
            (date(2020, 6, 1), "80.01"),
            (date(2021, 1, 1), "100"),
        ]);

        assert_eq!(rolling(&closes, None, 1).fell_percent, dec("0"));
    }

    #[test]
    fn a_series_shorter_than_the_horizon_has_no_periods() {
        let closes = series(&[(date(2020, 1, 1), "100"), (date(2020, 6, 1), "110")]);

        for years in HORIZONS {
            let odds = rolling(&closes, None, years);
            assert_eq!(odds.periods, 0);
            assert!(!odds.has_history());
            assert_eq!(odds.best_percent, None);
        }
    }

    #[test]
    fn the_benchmark_share_counts_only_covered_periods() {
        let closes = series(&[
            (date(2020, 1, 1), "100"),
            (date(2021, 1, 1), "110"),
            (date(2022, 1, 1), "120"),
        ]);
        // The benchmark has no close on 2022-01-01, so the second period's
        // benchmark edge is missing.
        let benchmark = series(&[(date(2020, 1, 1), "100"), (date(2021, 1, 1), "105")]);

        let odds = rolling(&closes, Some(&benchmark), 1);

        assert_eq!(odds.periods, 2);
        let beat = odds.beat.expect("a benchmark");
        assert_eq!(beat.periods, 1, "only the first period has both edges");
        assert_eq!(beat.percent, dec("100"));
    }

    #[test]
    fn an_even_count_takes_the_middle_two() {
        let closes = series(&[
            (date(2020, 1, 1), "100"),
            (date(2021, 1, 1), "110"),
            (date(2022, 1, 1), "132"),
        ]);

        let odds = rolling(&closes, None, 1);

        assert_eq!(odds.periods, 2);
        assert_eq!(odds.median_percent, Some(dec("15")));
    }

    #[test]
    fn the_outlook_measures_all_three_horizons() {
        let odds = horizons(&rising(), None);

        assert_eq!(odds.map(|one| one.years), [1, 3, 5]);
    }
}
