//! The two market signals the alert pass reads: the benchmark's fall over five
//! trading days, and the volatility index's close.
//!
//! Both readings end at the newest close before today, because today's stored
//! price can be an intraday quote for a market still open at the pass. A stored
//! index close answers first while it is fresh; the provider's own series, read
//! over a short window and cached for the day, answers otherwise.

use jiff::civil::Date;
use rust_decimal::Decimal;
use saffron_db::{alerts::Rule, instruments, portfolios::Portfolio, prices};

use super::{
    RuleKind,
    evaluate::{Candidate, fired, threshold},
};
use crate::{error::ApiResult, state::AppState};

/// How many trading days a market fall is measured over.
const MARKET_DAYS: usize = 5;

/// The calendar window a five-trading-day reading is looked for in, wide enough
/// for any run of holidays.
const MARKET_WINDOW_DAYS: i64 = 30;

/// Where the volatility index is listed.
const VIX_SYMBOL: &str = "^VIX";

/// How old a stored index close may be before the provider's own series is
/// preferred to it.
const VIX_MAX_AGE_DAYS: i64 = 5;

/// How old a benchmark's newest close may be for a fall to be read from it.
const MARKET_MAX_AGE_DAYS: i64 = 7;

/// The benchmark's fall over the last five trading days, in percent.
///
/// The sixth newest close is the start, so exactly five stored trading days
/// pass between the two prices.
pub(super) async fn fall(
    state: &AppState,
    portfolio: &Portfolio,
    rule: &Rule,
    today: Date,
) -> ApiResult<Option<Candidate>> {
    let Some(limit) = threshold(rule) else {
        return Ok(None);
    };
    let Some(instrument_id) = crate::performance::benchmark_instrument(state, portfolio).await?
    else {
        return Ok(None);
    };
    let from = today
        .checked_sub(jiff::Span::new().days(MARKET_WINDOW_DAYS))
        .unwrap_or(today);
    // The reading ends at the newest close before today: today's stored price
    // can be an intraday quote for a market still open at the pass, and a dip
    // that recovers by the close is not a fall.
    let closes: Vec<(Date, Decimal)> = prices::between(&state.pool, &[instrument_id], from, today)
        .await?
        .into_iter()
        .filter(|price| price.date < today)
        .map(|price| (price.date, price.close))
        .collect();
    // A stale series must not keep re-firing the same old fall every day.
    let fresh = today
        .checked_sub(jiff::Span::new().days(MARKET_MAX_AGE_DAYS))
        .unwrap_or(today);
    if closes.last().is_none_or(|(date, _)| *date < fresh) {
        return Ok(None);
    }
    let closes: Vec<Decimal> = closes.into_iter().map(|(_, close)| close).collect();
    // The sixth newest close is the start, so exactly five stored trading days
    // pass between the two prices; fewer closes answer nothing rather than a
    // shorter window called five days.
    let Some(start) = closes
        .len()
        .checked_sub(MARKET_DAYS + 1)
        .and_then(|index| closes.get(index))
        .copied()
    else {
        return Ok(None);
    };
    let Some(latest) = closes.last().copied() else {
        return Ok(None);
    };
    if start <= Decimal::ZERO {
        return Ok(None);
    }
    let fall = start
        .checked_sub(latest)
        .and_then(|gap| gap.checked_div(start))
        .and_then(|share| share.checked_mul(Decimal::from(100)))
        .unwrap_or_default();
    // Stored and pushed at two decimals: the ratio rarely terminates.
    Ok((fall >= limit).then(|| {
        fired(
            rule,
            RuleKind::MarketFall,
            Some(instrument_id),
            None,
            fall.round_dp(2),
        )
    }))
}

/// The volatility index's latest close, against the rule's threshold.
pub(super) async fn vix(
    state: &AppState,
    rule: &Rule,
    today: Date,
) -> ApiResult<Option<Candidate>> {
    let Some(limit) = threshold(rule) else {
        return Ok(None);
    };
    let Some((instrument_id, close)) = vix_close(state, today).await? else {
        return Ok(None);
    };
    Ok((close > limit).then(|| {
        fired(
            rule,
            RuleKind::MarketVix,
            instrument_id,
            instrument_id.is_none().then(|| VIX_SYMBOL.to_owned()),
            close,
        )
    }))
}

/// The index's latest close and the instrument it was read from.
///
/// A stored `^VIX` instrument answers first. Otherwise the provider's own
/// series answers, as it does for the stand-in indexes, so the signal works on
/// an installation that never added the instrument.
async fn vix_close(state: &AppState, today: Date) -> ApiResult<Option<(Option<i64>, Decimal)>> {
    // A stored close answers first, but only while it is fresh: an instrument
    // whose refresh has stopped must not shadow the provider's series. The
    // newest close strictly before today is the one read, so a fresh yesterday
    // still answers while today's bar, which can be intraday, does not.
    let fresh = today
        .checked_sub(jiff::Span::new().days(VIX_MAX_AGE_DAYS))
        .unwrap_or(today);
    if let Some(instrument_id) =
        instruments::id_by_listing(&state.pool, saffron_market::yahoo::PROVIDER, VIX_SYMBOL).await?
        && let Some(price) = prices::between(&state.pool, &[instrument_id], fresh, today)
            .await?
            .into_iter()
            .rfind(|price| price.date < today)
    {
        return Ok(Some((Some(instrument_id), price.close)));
    }
    // The provider's own series, read over the window the signal needs and
    // cached for the day so a second portfolio in the same pass, and a manual
    // run, ask the provider once.
    let Some(history) = crate::stand_in::recent(state, VIX_SYMBOL, MARKET_WINDOW_DAYS, today).await
    else {
        return Ok(None);
    };
    Ok(history
        .closes
        .iter()
        .rfind(|close| close.date < today)
        .map(|close| (None, close.close)))
}
