//! Filling the days a fund has no price for between two it has.
//!
//! The newest-price refresh stores one NAV, and the Yahoo backfill only extends
//! a history toward older days, so a fund that went without a source for a while
//! keeps a hole. FT serves daily NAVs, so each refreshed fund's hole is asked
//! for there. A day that has a price, from a provider or by hand, is not touched.

use std::collections::BTreeSet;

use jiff::{Timestamp, civil::Date};
use saffron_core::{
    freshness::{business_days_after, is_business_day},
    instrument::{InstrumentKind, Isin},
};
use saffron_db::{
    instruments::PriceListing,
    prices::{self, Price},
};
use saffron_market::{DailyClose, MarketError, ft};

use super::start_of;
use crate::{error::ApiResult, settings::ft_fallback, state::AppState};

/// How far back a hole is looked for.
pub const GAP_LOOKBACK_DAYS: i64 = 365;

/// Fills the holes of the funds in `asked`, and returns how many prices were
/// stored. A failed request is logged and waits for the fund's next refresh.
pub(super) async fn fill(
    state: &AppState,
    asked: &[PriceListing],
    now: Timestamp,
) -> ApiResult<usize> {
    if !ft_fallback(state).await? {
        return Ok(0);
    }
    let today = now.to_zoned_datetime(state.timezone.clone()).date();
    let Ok(from) = today.checked_sub(jiff::Span::new().days(GAP_LOOKBACK_DAYS)) else {
        return Ok(0);
    };
    let mut seen = BTreeSet::new();
    let mut stored = 0;
    for listing in asked {
        let id = listing.instrument_id;
        if listing.kind != InstrumentKind::Fund || !seen.insert(id) {
            continue;
        }
        let Some(isin) = listing.isin.as_deref().and_then(Isin::parse) else {
            continue;
        };
        let mut days: BTreeSet<Date> = prices::history(&state.pool, id, from)
            .await?
            .into_iter()
            .map(|price| price.date)
            .collect();
        let Some(gap) = missing_span(&days) else {
            continue;
        };
        if known_unfilled(state, id) == Some(gap) {
            continue;
        }
        let closes = match closes_in(state, listing, &isin, gap).await {
            Ok(closes) => closes,
            Err(error) => {
                tracing::warn!(%error, %isin, "FT history for a price gap failed");
                continue;
            }
        };
        let rows: Vec<Price> = closes
            .into_iter()
            .filter(|close| gap.0 <= close.date && close.date <= gap.1)
            .filter(|close| days.insert(close.date))
            .map(|close| Price {
                instrument_id: id,
                date: close.date,
                close: close.close,
                currency: listing.instrument_currency.clone(),
                source: ft::PROVIDER.to_owned(),
                as_of: start_of(close.date),
                checked_at: now,
            })
            .collect();
        stored += prices::record_all(&state.pool, &rows).await?;
        remember_unfilled(state, id, missing_span(&days));
    }
    Ok(stored)
}

/// FT's NAVs over `gap`; none when FT does not list the fund or prices it in
/// another currency.
async fn closes_in(
    state: &AppState,
    listing: &PriceListing,
    isin: &Isin,
    gap: (Date, Date),
) -> Result<Vec<DailyClose>, MarketError> {
    let fund = match state.market.ft.find_fund(isin).await {
        Ok(fund) => fund,
        Err(MarketError::NotFound) => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    if fund.currency != listing.instrument_currency {
        return Ok(Vec::new());
    }
    state.market.ft.history(&fund, gap.0, gap.1).await
}

/// The first and last business day missing between the days in `days`, or `None`
/// when no business day is missing there.
fn missing_span(days: &BTreeSet<Date>) -> Option<(Date, Date)> {
    let mut span: Option<(Date, Date)> = None;
    for (before, after) in days.iter().zip(days.iter().skip(1)) {
        let Ok(last_between) = after.yesterday() else {
            continue;
        };
        if business_days_after(*before, last_between) == 0 {
            continue;
        }
        let first = next_business_day(*before)?;
        let last = previous_business_day(*after)?;
        span = Some((span.map_or(first, |(start, _)| start), last));
    }
    span
}

fn next_business_day(day: Date) -> Option<Date> {
    let mut next = day.tomorrow().ok()?;
    while !is_business_day(next) {
        next = next.tomorrow().ok()?;
    }
    Some(next)
}

fn previous_business_day(day: Date) -> Option<Date> {
    let mut previous = day.yesterday().ok()?;
    while !is_business_day(previous) {
        previous = previous.yesterday().ok()?;
    }
    Some(previous)
}

/// The hole FT already answered for and could not fill, such as a holiday.
fn known_unfilled(state: &AppState, instrument_id: i64) -> Option<(Date, Date)> {
    state
        .unfilled_gaps
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&instrument_id)
        .copied()
}

fn remember_unfilled(state: &AppState, instrument_id: i64, gap: Option<(Date, Date)>) {
    let mut gaps = state
        .unfilled_gaps
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match gap {
        Some(gap) => gaps.insert(instrument_id, gap),
        None => gaps.remove(&instrument_id),
    };
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn span(days: &[Date]) -> Option<(Date, Date)> {
        missing_span(&days.iter().copied().collect())
    }

    #[test]
    fn a_weekend_is_no_gap() {
        // 2026-12-04 is a Friday.
        assert_eq!(span(&[date(2026, 12, 4), date(2026, 12, 7)]), None);
    }

    #[test]
    fn the_span_runs_from_the_first_missing_day_to_the_last() {
        let days = [
            date(2026, 12, 2),
            date(2026, 12, 8),
            date(2026, 12, 9),
            date(2026, 12, 14),
        ];

        assert_eq!(
            span(&days),
            Some((date(2026, 12, 3), date(2026, 12, 11))),
            "the weekend before the 14th is not part of it"
        );
    }

    #[test]
    fn one_price_has_nothing_between() {
        assert_eq!(span(&[date(2026, 12, 2)]), None);
    }
}
