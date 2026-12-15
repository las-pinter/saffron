//! Stand-in index history: one fetch per symbol and local day, shared by the
//! data odds and the stress replays so repeat views do not ask the provider
//! again.
//!
//! A cached series is reused when it reaches at least as far back as the caller
//! asks for, and widened once when a later caller asks for more: the odds read
//! the last twenty years, while the stress replays reach back to 2007, so the
//! two share whichever series is wider rather than each fetching its own.

use std::sync::Arc;

use jiff::{Span, civil::Date};
use saffron_market::History;

use crate::{refresh::HISTORY_YEARS, state::AppState};

/// The stand-in's history for the local day, from `from` on.
///
/// `from` is the earliest close the caller can use. `None` when the provider
/// does not answer; the failure is logged here and the caller treats the series
/// as empty, so a holding reads unmeasured rather than invented.
pub(crate) async fn history(
    state: &AppState,
    symbol: &str,
    from: Date,
    today: Date,
) -> Option<Arc<History>> {
    if let Some(cached) = cached(state, symbol, from, today) {
        return Some(cached);
    }
    // Never narrow a series fetched earlier today: a second caller that needs
    // more history widens the one in hand.
    let from = match state
        .stand_in_history
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(symbol)
    {
        Some((fetched, earliest, _)) if *fetched == today => (*earliest).min(from),
        _ => from.min(default_from(today)),
    };
    let history = match state.market.yahoo.history(symbol, from, today).await {
        Ok(history) => Arc::new(history),
        Err(error) => {
            tracing::warn!(%error, %symbol, "stand-in history failed");
            return None;
        }
    };
    let mut cache = state
        .stand_in_history
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    cache.retain(|_, (fetched, _, _)| *fetched == today);
    cache.insert(symbol.to_owned(), (today, from, Arc::clone(&history)));
    Some(history)
}

/// A short series for a caller that needs only the newest closes, cached for
/// the day beside the stand-in series.
///
/// The window is fetched as asked rather than widened to the odds' span, and a
/// cached series is never narrowed: a wider series already in hand answers, and
/// a narrower one is replaced by the wider.
pub(crate) async fn recent(
    state: &AppState,
    symbol: &str,
    days: i64,
    today: Date,
) -> Option<Arc<History>> {
    let from = today.checked_sub(Span::new().days(days)).unwrap_or(today);
    if let Some(cached) = cached(state, symbol, from, today) {
        return Some(cached);
    }
    let history = match state.market.yahoo.history(symbol, from, today).await {
        Ok(history) => Arc::new(history),
        Err(error) => {
            tracing::warn!(%error, %symbol, "a recent series failed");
            return None;
        }
    };
    let mut cache = state
        .stand_in_history
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    cache.retain(|_, (fetched, _, _)| *fetched == today);
    let wider = cache
        .get(symbol)
        .is_some_and(|(_, earliest, _)| *earliest <= from);
    if !wider {
        cache.insert(symbol.to_owned(), (today, from, Arc::clone(&history)));
    }
    Some(history)
}

/// The span the data odds always read, so a caller's own window never narrows
/// what a later view wants.
fn default_from(today: Date) -> Date {
    today
        .checked_sub(Span::new().years(HISTORY_YEARS))
        .unwrap_or(today)
}

/// The day's cached history for `symbol`, when it was fetched today and reaches
/// back to `from`.
fn cached(state: &AppState, symbol: &str, from: Date, today: Date) -> Option<Arc<History>> {
    let cache = state
        .stand_in_history
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    cache
        .get(symbol)
        .filter(|(fetched, earliest, _)| *fetched == today && *earliest <= from)
        .map(|(_, _, history)| Arc::clone(history))
}
