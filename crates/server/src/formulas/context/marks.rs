//! What a holding formula reads beyond the position: its fall from the peak in
//! the risk dashboard's window, and the broken mark on the owner's reason.

use std::collections::{BTreeMap, BTreeSet};

use jiff::Span;
use jiff::civil::Date;
use rust_decimal::Decimal;
use saffron_db::{prices, reasons};

use crate::{error::ApiResult, risk::WINDOW_YEARS, state::AppState};

/// What a holding formula reads beyond the position: how far the price has
/// fallen from its peak in the risk dashboard's window, and whether the owner
/// marked the reason for holding it broken.
#[derive(Debug, Default)]
pub struct Marks {
    pub(super) fall: BTreeMap<i64, Decimal>,
    pub(super) broken: BTreeSet<i64>,
}

impl Marks {
    pub(super) fn fall(&self, instrument: i64) -> Option<Decimal> {
        self.fall.get(&instrument).copied()
    }

    pub(super) fn broken(&self, instrument: i64) -> bool {
        self.broken.contains(&instrument)
    }
}

/// A holding's classification, as its text fields carry it.
#[derive(Debug, Clone, Copy)]
pub struct Classification<'a> {
    /// The instrument's kind.
    pub kind: &'a str,
    /// Its asset class.
    pub asset_class: &'a str,
    /// Its region.
    pub region: &'a str,
}

/// The peak fall and the broken mark of every held instrument, read once for
/// the portfolio rather than once per holding.
pub(super) async fn read(
    state: &AppState,
    portfolio: i64,
    held: &BTreeSet<i64>,
    today: Date,
) -> ApiResult<Marks> {
    let broken: BTreeSet<i64> = reasons::all(&state.pool, portfolio)
        .await?
        .into_iter()
        .filter(|(_, reason)| reason.broken_at.is_some())
        .map(|(instrument, _)| instrument)
        .collect();
    let from = today
        .checked_sub(Span::new().years(WINDOW_YEARS))
        .unwrap_or(today);
    let ids: Vec<i64> = held.iter().copied().collect();
    let mut series: BTreeMap<i64, Vec<Decimal>> = BTreeMap::new();
    if !ids.is_empty() {
        for price in prices::between(&state.pool, &ids, from, today).await? {
            series
                .entry(price.instrument_id)
                .or_default()
                .push(price.close);
        }
    }
    Ok(Marks {
        fall: falls(series),
        broken,
    })
}

/// Each series' fall from its highest close, in percent of that peak.
///
/// The series is in the instrument's own currency, so a currency move is not
/// read as a fall.
fn falls(series: BTreeMap<i64, Vec<Decimal>>) -> BTreeMap<i64, Decimal> {
    series
        .into_iter()
        .filter_map(|(instrument, closes)| {
            let peak = closes.iter().copied().max()?;
            let latest = closes.last().copied()?;
            if peak <= Decimal::ZERO {
                return None;
            }
            let gap = peak.checked_sub(latest)?;
            let share = gap.checked_div(peak)?.checked_mul(Decimal::from(100))?;
            Some((instrument, share))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fall_is_measured_from_the_highest_close() {
        let series = BTreeMap::from([(
            1,
            vec![Decimal::from(10), Decimal::from(40), Decimal::from(30)],
        )]);
        assert_eq!(falls(series).get(&1).copied(), Some(Decimal::from(25)));
    }

    #[test]
    fn a_series_with_no_positive_close_has_no_fall() {
        let series = BTreeMap::from([(1, vec![Decimal::ZERO, Decimal::ZERO])]);
        assert!(falls(series).is_empty());
    }
}
