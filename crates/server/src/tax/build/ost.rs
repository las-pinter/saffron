//! Equity savings accounts: their deposits, withdrawals, and close, and the
//! fair value each withdrawal or close needs.

use jiff::{civil::Date, tz::TimeZone};
use rust_decimal::Decimal;
use saffron_core::{
    book::{self, AccountKind},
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
        let book = book::read_until(self.accounts, self.transactions, date).map_err(|error| {
            ApiError::internal(format!("the stored book is not valid: {error}"))
        })?;
        self.of(account_id, &book, date)
    }

    /// One account's value just before one row: every row the book orders
    /// before it, and no later row of the same day.
    fn before(&self, account_id: i64, date: Date, kind: book::Kind, id: i64) -> ApiResult<Decimal> {
        let before: Vec<book::Transaction> = self
            .transactions
            .iter()
            .filter(|row| (row.date, row.kind.rank(), row.id) < (date, kind.rank(), id))
            .cloned()
            .collect();
        let book = book::read(self.accounts, &before).map_err(|error| {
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
