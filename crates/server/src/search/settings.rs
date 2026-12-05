//! Search settings: the sealed Exa key, the switch for the scheduled jobs, and
//! the price one search costs.

use std::str::FromStr;

use rust_decimal::Decimal;
use saffron_db::settings;

use crate::{
    ai,
    error::{ApiError, ApiResult},
    settings::text,
    state::AppState,
};

/// The sealed Exa API key.
pub const EXA_KEY: &str = "ai.exa_key";
/// The sealing purpose of the Exa key.
pub const EXA_KEY_PURPOSE: &str = "ai.exa_key";
/// The Exa endpoint root, replaced for a proxy.
pub const EXA_BASE: &str = "ai.exa_base";
/// Whether the scheduled AI jobs may search; the ask box has its own switch.
pub const SCHEDULED_SEARCH: &str = "ai.scheduled_search";
/// The price of one search in EUR.
pub const SEARCH_PRICE_EUR: &str = "ai.search_price_eur";

/// The price used until an administrator chooses another.
pub const DEFAULT_SEARCH_PRICE: Decimal = Decimal::from_parts(5, 0, 0, false, 3);
/// The largest price one search may be given, in EUR.
pub const MAX_SEARCH_PRICE: Decimal = Decimal::ONE;

/// The sealed Exa key, opened, or `None` when none is stored.
pub async fn key(state: &AppState) -> ApiResult<Option<String>> {
    ai::open_key(state, EXA_KEY, EXA_KEY_PURPOSE).await
}

/// The Exa endpoint root: the stored one, or the live endpoint.
pub async fn base(state: &AppState) -> ApiResult<String> {
    let stored = text(state, EXA_BASE).await?;
    if stored.is_empty() {
        return Ok(crate::search::LIVE_URL.to_owned());
    }
    // Checked on every read: a base stored by an older build must not send the
    // key over plain http.
    let url = ai::endpoint::url(&stored)?;
    Ok(url.to_string().trim_end_matches('/').to_owned())
}

/// Whether the scheduled jobs may search.
pub async fn scheduled(state: &AppState) -> ApiResult<bool> {
    match settings::get(&state.pool, SCHEDULED_SEARCH)
        .await?
        .as_deref()
    {
        None | Some("off") => Ok(false),
        Some("on") => Ok(true),
        Some(other) => Err(ApiError::internal(format!(
            "setting {SCHEDULED_SEARCH} holds {other:?}, not on or off"
        ))),
    }
}

/// The price of one search in EUR: the stored value, or the built-in default
/// when none is stored or the stored one is unreadable.
pub async fn price(state: &AppState) -> ApiResult<Decimal> {
    let stored = text(state, SEARCH_PRICE_EUR).await?;
    if stored.trim().is_empty() {
        return Ok(DEFAULT_SEARCH_PRICE);
    }
    if let Some(price) = parse_price(&stored) {
        return Ok(price);
    }
    tracing::warn!(
        %stored,
        "the stored search price is unreadable; the default is used"
    );
    Ok(DEFAULT_SEARCH_PRICE)
}

/// A search price from stored or submitted text: an amount in EUR from zero to
/// [`MAX_SEARCH_PRICE`].
#[must_use]
pub fn parse_price(text: &str) -> Option<Decimal> {
    Decimal::from_str(text.trim())
        .ok()
        .filter(|price| !price.is_sign_negative() && *price <= MAX_SEARCH_PRICE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_price_is_an_amount_from_zero_to_one() {
        assert_eq!(parse_price("0"), Some(Decimal::ZERO));
        assert_eq!(parse_price(" 0.005 "), Some(DEFAULT_SEARCH_PRICE));
        assert_eq!(parse_price("1"), Some(MAX_SEARCH_PRICE));
        assert_eq!(parse_price("-0.01"), None);
        assert_eq!(parse_price("1.01"), None);
        assert_eq!(parse_price("free"), None);
        assert_eq!(parse_price(""), None);
    }
}
