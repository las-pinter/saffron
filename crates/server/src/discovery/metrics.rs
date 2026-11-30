//! The scan metrics and the fit score: plain arithmetic over stored prices.

use jiff::civil::Date;
use rust_decimal::Decimal;

/// How far the six-month return weighs in the fit.
const RETURN_WEIGHT: Decimal = Decimal::from_parts(30, 0, 0, false, 0);
/// How far the fee weighs.
const FEE_WEIGHT: Decimal = Decimal::from_parts(20, 0, 0, false, 0);
/// How far the drawdown weighs.
const DRAWDOWN_WEIGHT: Decimal = Decimal::from_parts(20, 0, 0, false, 0);
/// How far closing the allocation drift weighs.
const DRIFT_WEIGHT: Decimal = Decimal::from_parts(30, 0, 0, false, 0);
/// A fee at this percent or above scores zero.
const FEE_CEILING: Decimal = Decimal::from_parts(15, 0, 0, false, 1);
/// A drawdown at this percent or more scores zero.
const DRAWDOWN_CEILING: Decimal = Decimal::from_parts(40, 0, 0, false, 0);
/// A gap of this many points closes the drift fully.
const DRIFT_CEILING: Decimal = Decimal::from_parts(10, 0, 0, false, 0);
/// The score an unknown fee or a class without a target gets.
const UNKNOWN: Decimal = Decimal::from_parts(5, 0, 0, false, 1);

/// One instrument's scan metrics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Metrics {
    /// The six-month return in percent.
    pub return_6m: Decimal,
    /// The largest fall from a peak inside the window, in percent (positive).
    pub drawdown: Decimal,
    /// The day the last price belongs to.
    pub as_of: Date,
}

/// One stored close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Close {
    /// The trading day.
    pub date: Date,
    /// The close or NAV.
    pub value: Decimal,
}

/// The metrics of `closes`, oldest first, over the window from `start`.
///
/// The return runs from the first close inside the window to the last; the
/// drawdown is the largest fall from a running peak over the same closes.
#[must_use]
pub fn compute(closes: &[Close], start: Date) -> Option<Metrics> {
    let window: Vec<&Close> = closes.iter().filter(|close| close.date >= start).collect();
    // One close has no return and no fall from a peak: it is not a measurement.
    if window.len() < 2 {
        return None;
    }
    let first = *window.first()?;
    let last = *window.last()?;
    if first.value <= Decimal::ZERO || last.value <= Decimal::ZERO {
        return None;
    }
    let return_6m = (last.value / first.value - Decimal::ONE) * Decimal::from(100);
    let mut peak = first.value;
    let mut drawdown = Decimal::ZERO;
    for close in &window {
        if close.value > peak {
            peak = close.value;
        }
        let fall = (peak - close.value) / peak * Decimal::from(100);
        if fall > drawdown {
            drawdown = fall;
        }
    }
    Some(Metrics {
        return_6m,
        drawdown,
        as_of: last.date,
    })
}

/// The return percentile of each instrument, from 0 (worst) to 1 (best).
///
/// A tie keeps the order of the ids, so the same scan always ranks the same. A
/// lone instrument is not ranked against anything and scores as the best.
#[must_use]
pub fn percentiles(returns: &[(i64, Decimal)]) -> Vec<(i64, Decimal)> {
    if returns.len() <= 1 {
        return returns.iter().map(|(id, _)| (*id, Decimal::ONE)).collect();
    }
    let mut ranked = returns.to_vec();
    ranked.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
    let last = Decimal::from(ranked.len() - 1);
    ranked
        .into_iter()
        .enumerate()
        .map(|(rank, (id, _))| (id, Decimal::from(rank) / last))
        .collect()
}

/// What one candidate brings to the fit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FitInput {
    /// Its return percentile, from 0 to 1.
    pub return_score: Decimal,
    /// Its fee in percent, when known.
    pub fee_percent: Option<Decimal>,
    /// Its drawdown in percent (positive).
    pub drawdown: Decimal,
    /// How many points it would close the class's gap to the target, when the
    /// class has a target.
    pub drift_points: Option<Decimal>,
}

/// The fit in percent, from 0 to 100, rounded to one decimal.
#[must_use]
pub fn fit(input: &FitInput) -> Decimal {
    let fee_score = input
        .fee_percent
        .map_or(UNKNOWN, |fee| clamp(Decimal::ONE - fee / FEE_CEILING));
    let drawdown_score = clamp(Decimal::ONE - input.drawdown / DRAWDOWN_CEILING);
    let drift_score = input
        .drift_points
        .map_or(UNKNOWN, |points| clamp(points / DRIFT_CEILING));
    let score = clamp(input.return_score) * RETURN_WEIGHT
        + fee_score * FEE_WEIGHT
        + drawdown_score * DRAWDOWN_WEIGHT
        + drift_score * DRIFT_WEIGHT;
    score.round_dp(1)
}

/// `value`, held between zero and one.
fn clamp(value: Decimal) -> Decimal {
    value.max(Decimal::ZERO).min(Decimal::ONE)
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;

    fn close(day: &str, value: &str) -> Close {
        Close {
            date: Date::from_str(day).expect("date"),
            value: Decimal::from_str(value).expect("value"),
        }
    }

    #[test]
    fn the_metrics_follow_the_window() {
        let closes = [
            close("2026-01-01", "80"),
            close("2026-05-01", "100"),
            close("2026-08-01", "80"),
            close("2026-11-01", "120"),
        ];

        let metrics =
            compute(&closes, Date::from_str("2026-05-01").expect("date")).expect("metrics");

        assert_eq!(metrics.return_6m, Decimal::from(20));
        assert_eq!(metrics.drawdown, Decimal::from(20));
        assert_eq!(metrics.as_of, Date::from_str("2026-11-01").expect("date"));
    }

    #[test]
    fn a_series_without_two_windowed_closes_has_no_metrics() {
        let start = Date::from_str("2026-05-01").expect("date");

        // No close inside the window, and exactly one: neither is a measurement.
        for closes in [
            vec![close("2026-01-01", "100")],
            vec![close("2026-06-01", "100")],
        ] {
            assert!(compute(&closes, start).is_none(), "{closes:?}");
        }
    }

    #[test]
    fn the_percentiles_rank_the_best_return_highest() {
        let ranked = percentiles(&[
            (1, Decimal::from(5)),
            (2, Decimal::from(-2)),
            (3, Decimal::from(12)),
        ]);

        let by_id: std::collections::BTreeMap<i64, Decimal> = ranked.into_iter().collect();
        assert_eq!(by_id[&3], Decimal::ONE);
        assert_eq!(by_id[&2], Decimal::ZERO);
        assert_eq!(by_id[&1], Decimal::from_str("0.5").expect("half"));

        // A lone candidate is not ranked against anything: the best.
        assert_eq!(percentiles(&[(5, Decimal::from(-3))]), [(5, Decimal::ONE)]);
    }

    #[test]
    fn the_fit_weighs_every_part() {
        let best = fit(&FitInput {
            return_score: Decimal::ONE,
            fee_percent: Some(Decimal::ZERO),
            drawdown: Decimal::ZERO,
            drift_points: Some(Decimal::from(20)),
        });
        let worst = fit(&FitInput {
            return_score: Decimal::ZERO,
            fee_percent: Some(Decimal::from(2)),
            drawdown: Decimal::from(50),
            drift_points: Some(Decimal::from(-5)),
        });

        assert_eq!(best, Decimal::from(100));
        assert_eq!(worst, Decimal::ZERO);
    }

    #[test]
    fn an_unknown_fee_or_target_sits_in_the_middle() {
        let neutral = fit(&FitInput {
            return_score: Decimal::ZERO,
            fee_percent: None,
            drawdown: Decimal::from(40),
            drift_points: None,
        });

        // Half the fee weight and half the drift weight.
        assert_eq!(neutral, Decimal::from(25));
    }
}
