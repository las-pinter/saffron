//! FX conversion windows: the stored ECB days a view converts through, so a
//! long price series becomes base-currency closes with a missing rate dropped.

use jiff::civil::Date;
use rust_decimal::Decimal;
use saffron_core::performance::Close;
use saffron_db::{fx, prices::Price};

use crate::{error::ApiResult, state::AppState};

/// The ECB days one conversion window reads from, and its base currency.
pub(crate) struct FxWindow {
    /// The portfolio's base currency.
    base: String,
    /// The ECB days, oldest first, for converting a close to the base.
    days: Vec<(Date, fx::Day)>,
}

impl FxWindow {
    /// The window from `from` through `to`.
    pub(crate) async fn between(
        state: &AppState,
        from: Date,
        to: Date,
        base: &str,
    ) -> ApiResult<Self> {
        Ok(Self {
            base: base.to_owned(),
            days: fx::between_with_prior(&state.pool, from, to).await?,
        })
    }

    /// `amount` in `currency` on `date` in the base currency, or `None` when a
    /// rate is missing, so a wrong number is never invented.
    pub(crate) fn value(&self, date: Date, amount: Decimal, currency: &str) -> Option<Decimal> {
        if currency == self.base {
            return Some(amount);
        }
        let day = fx::day_at(&self.days, date)?;
        fx::convert_with(day, amount, currency, &self.base)
    }

    /// A fetched history as base-currency closes, keeping only the ones with a
    /// rate.
    pub(crate) fn history_closes(&self, history: &saffron_market::History) -> Vec<Close> {
        history
            .closes
            .iter()
            .filter_map(|close| {
                Some(Close {
                    date: close.date,
                    value: self.value(close.date, close.close, &history.currency)?,
                })
            })
            .collect()
    }

    /// `points` as base-currency closes, keeping only the ones with a rate.
    pub(crate) fn closes(&self, points: &[Price]) -> Vec<Close> {
        points
            .iter()
            .filter_map(|point| {
                Some(Close {
                    date: point.date,
                    value: self.value(point.date, point.close, &point.currency)?,
                })
            })
            .collect()
    }
}
