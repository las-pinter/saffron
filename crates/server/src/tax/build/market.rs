//! The market data the estimate needs: the prices that mark an equity savings
//! account and the ECB days that convert every event to euro.

use std::collections::BTreeMap;

use jiff::civil::Date;
use rust_decimal::Decimal;
use saffron_db::{accounts, fx, prices, transactions};

use crate::{error::ApiResult, state::AppState};

/// The refusal of a conversion with no rate.
pub(super) fn missing_rate(base: &str, currency: &str, date: Date) -> crate::error::ApiError {
    crate::error::ApiError::conflict(
        "fx_missing",
        format!("there is no {base} rate for {currency} on {date}"),
    )
}

/// The stored prices, by instrument, oldest first.
#[derive(Debug)]
pub(in crate::tax) struct Quotes {
    by_instrument: BTreeMap<i64, Vec<prices::Price>>,
}

impl Quotes {
    /// The newest close on or before `date`.
    pub(super) fn close_on(&self, instrument: i64, date: Date) -> Option<&prices::Price> {
        let list = self.by_instrument.get(&instrument)?;
        let index = list.partition_point(|price| price.date <= date);
        (index > 0).then(|| &list[index - 1])
    }
}

/// Loads the prices of `ids` up to `today`.
pub(super) async fn quotes_of(state: &AppState, ids: &[i64], today: Date) -> ApiResult<Quotes> {
    let mut by_instrument: BTreeMap<i64, Vec<prices::Price>> = BTreeMap::new();
    for price in prices::until(&state.pool, ids, today).await? {
        by_instrument
            .entry(price.instrument_id)
            .or_default()
            .push(price);
    }
    Ok(Quotes { by_instrument })
}

/// The ECB days the events need, oldest first.
#[derive(Debug)]
pub(in crate::tax) struct Rates {
    days: Vec<(Date, fx::Day)>,
}

impl Rates {
    /// One unit of `from` in `to` on `date`'s rate, or the last one before it.
    pub(super) fn rate(&self, date: Date, from: &str, to: &str) -> Option<Decimal> {
        if from == to {
            return Some(Decimal::ONE);
        }
        let index = self.days.partition_point(|(day, _)| *day <= date);
        let (_, day) = self.days.get(index.checked_sub(1)?)?;
        fx::convert_with(day, Decimal::ONE, from, to)
    }
}

/// Loads the rates from the earliest event the estimate can see through `today`.
pub(super) async fn rates_of(
    state: &AppState,
    stored: &[transactions::Transaction],
    accounts: &[accounts::Account],
    today: Date,
) -> ApiResult<Rates> {
    let earliest = stored
        .iter()
        .map(|row| row.date)
        .chain(accounts.iter().filter_map(|account| {
            account
                .closed_at
                .as_deref()
                .and_then(|text| text.get(..10))
                .and_then(|text| text.parse::<Date>().ok())
        }))
        .min()
        .unwrap_or(today);
    Ok(Rates {
        days: fx::between_with_prior(&state.pool, earliest, today).await?,
    })
}
