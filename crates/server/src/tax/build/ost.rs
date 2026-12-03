//! Equity savings accounts: their deposits, withdrawals, and close, the fair
//! value each withdrawal or close needs, and the rules the app does not enforce.
//!
//! The rows arrive sorted once, so an event reads the prefix before it instead
//! of rebuilding a filtered copy of the whole book.

use std::collections::BTreeMap;

use jiff::{civil::Date, tz::TimeZone};
use rust_decimal::Decimal;
use saffron_core::{
    book::{self, AccountKind},
    instrument::InstrumentKind,
    tax::{self, OstKind},
};
use saffron_db::{accounts, transactions};

use super::{
    market::{Quotes, Rates},
    missing_rate, row_rate,
};
use crate::error::{ApiError, ApiResult};

/// The data a fair value reads.
#[derive(Debug, Clone, Copy)]
pub(super) struct Valuation<'a> {
    /// The accounts the book reads.
    pub accounts: &'a [book::Account],
    /// The transactions the book reads.
    pub transactions: &'a [book::Transaction],
    /// The closes that mark the holdings.
    pub quotes: &'a Quotes,
    /// The rates that convert the marks to the account's currency.
    pub rates: &'a Rates,
}

impl Valuation<'_> {
    /// One account's value at the close of `date`.
    fn at(&self, account_id: i64, date: Date) -> ApiResult<Decimal> {
        let cut = self.transactions.partition_point(|row| row.date <= date);
        self.read_prefix(account_id, cut, date)
    }

    /// One account's value just before one row: every row the book orders
    /// before it, and no later row of the same day.
    fn before(&self, account_id: i64, date: Date, kind: book::Kind, id: i64) -> ApiResult<Decimal> {
        let cut = self
            .transactions
            .partition_point(|row| (row.date, row.kind.rank(), row.id) < (date, kind.rank(), id));
        self.read_prefix(account_id, cut, date)
    }

    /// One account's value from the first `cut` rows, marked to `date`'s
    /// closes.
    fn read_prefix(&self, account_id: i64, cut: usize, date: Date) -> ApiResult<Decimal> {
        let book = book::read(self.accounts, &self.transactions[..cut]).map_err(|error| {
            ApiError::internal(format!("the stored book is not valid: {error}"))
        })?;
        self.of(account_id, &book, date)
    }

    /// One account's value from a read book, marked to `date`'s closes.
    fn of(&self, account_id: i64, book: &book::Book, date: Date) -> ApiResult<Decimal> {
        let account = book.accounts.get(&account_id).ok_or_else(|| {
            ApiError::internal("an equity savings account is missing from the book")
        })?;
        let mut value = account.cash;
        for (instrument, holding) in &account.holdings {
            let price = self.quotes.close_on(*instrument, date).ok_or_else(|| {
                ApiError::conflict(
                    "tax_needs_price",
                    format!("instrument {instrument} needs a price on or before {date}"),
                )
            })?;
            let rate = self
                .rates
                .rate(date, &price.currency, &account.currency)
                .ok_or_else(|| missing_rate(&account.currency, &price.currency, date))?;
            value += holding.quantity * price.close * rate;
        }
        Ok(value)
    }
}

/// The rules the app does not enforce about an equity savings account, as
/// notices: one open account at a time, and listed shares only.
pub(super) fn limit_notices(
    accounts: &[accounts::Account],
    stored: &[&transactions::Transaction],
    kinds: &BTreeMap<i64, InstrumentKind>,
    cut: Date,
    timezone: &TimeZone,
) -> Vec<String> {
    let ost: Vec<&accounts::Account> = accounts
        .iter()
        .filter(|account| account.kind == AccountKind::EquitySavings)
        .collect();
    if ost.is_empty() {
        return Vec::new();
    }
    let mut notices = Vec::new();
    let first_day = cut.with().month(1).day(1).build().unwrap_or(cut);
    let mut open: Vec<(Date, Date)> = ost
        .iter()
        .filter_map(|account| {
            let created = day_of(&account.created_at, timezone).unwrap_or(first_day);
            let closed = account
                .closed_at
                .as_deref()
                .and_then(|text| day_of(text, timezone));
            // A closed day still counts as open; the interval is clipped to the year.
            let start = created.max(first_day);
            let end = closed.map_or(cut, |day| day.min(cut));
            (start <= end).then_some((start, end))
        })
        .collect();
    open.sort_by_key(|(start, _)| *start);
    let overlapping = open.windows(2).any(|pair| pair[0].1 >= pair[1].0);
    if overlapping {
        notices.push(
            "The rules allow one open equity savings account at a time; the book has two at once."
                .to_owned(),
        );
    }
    let of_ost =
        |row: &&transactions::Transaction| ost.iter().any(|account| account.id == row.account_id);
    let foreign_units = stored.iter().any(|row| {
        of_ost(row)
            && row
                .instrument_id
                .and_then(|id| kinds.get(&id))
                .is_some_and(|kind| *kind != InstrumentKind::Stock)
    });
    if foreign_units {
        notices.push(
            "The rules allow only listed shares in an equity savings account; the book records \
             fund, ETF, bond, or other units in one."
                .to_owned(),
        );
    }
    notices
}

/// The day a stored timestamp names in the installation zone.
fn day_of(text: &str, timezone: &TimeZone) -> Option<Date> {
    text.parse::<jiff::Timestamp>()
        .ok()
        .map(|stamp| stamp.to_zoned_datetime(timezone.clone()).date())
        .or_else(|| text.get(..10).and_then(|day| day.parse::<Date>().ok()))
}

/// Every equity savings account's deposits, withdrawals, and close up to `cut`.
pub(super) fn events(
    valuation: &Valuation<'_>,
    accounts: &[accounts::Account],
    stored: &[transactions::Transaction],
    cut: Date,
    timezone: &TimeZone,
    base: &str,
) -> ApiResult<Vec<tax::OstEvent>> {
    let mut events = Vec::new();
    for account in accounts
        .iter()
        .filter(|account| account.kind == AccountKind::EquitySavings)
    {
        let to_base = |date: Date| {
            valuation
                .rates
                .rate(date, &account.currency, base)
                .ok_or_else(|| missing_rate(base, &account.currency, date))
        };
        for row in stored
            .iter()
            .filter(|row| row.account_id == account.id && row.date <= cut)
        {
            let account_rate = row_rate(&account.currency, row)?;
            match row.kind {
                book::Kind::Deposit => events.push(tax::OstEvent {
                    account_id: account.id,
                    date: row.date,
                    order: row.id,
                    kind: OstKind::Deposit,
                    amount: row.amount.unwrap_or_default() * account_rate * to_base(row.date)?,
                    fair_value: Decimal::ZERO,
                }),
                book::Kind::Withdrawal => {
                    let amount = row.amount.unwrap_or_default();
                    let value = valuation.before(account.id, row.date, row.kind, row.id)?;
                    events.push(tax::OstEvent {
                        account_id: account.id,
                        date: row.date,
                        order: row.id,
                        kind: OstKind::Withdrawal,
                        amount: amount * account_rate * to_base(row.date)?,
                        fair_value: value * to_base(row.date)?,
                    });
                }
                _ => {}
            }
        }
        if let Some(closed) = &account.closed_at {
            let date = closed
                .parse::<jiff::Timestamp>()
                .map_err(|error| {
                    ApiError::internal(format!("a close date is not a time: {error}"))
                })?
                .to_zoned_datetime(timezone.clone())
                .date();
            if date <= cut {
                let value = valuation.at(account.id, date)?;
                events.push(tax::OstEvent {
                    account_id: account.id,
                    date,
                    order: i64::MAX,
                    kind: OstKind::Close,
                    amount: Decimal::ZERO,
                    fair_value: value * to_base(date)?,
                });
            }
        }
    }
    events.sort_by_key(|event| (event.date, event.order, event.account_id));
    Ok(events)
}
