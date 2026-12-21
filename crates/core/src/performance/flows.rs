//! External flows: the money that crosses the edge of what the value counts.
//!
//! An account whose cash counts takes money in by deposit and out by
//! withdrawal; its trades and income only move value between its cash and its
//! holdings. An account whose cash does not count has no such edge inside it:
//! a buy is money put in, a sale money taken out, income is paid out as
//! return, and a standalone fee is money put in that the value never sees.
//! Its deposits and withdrawals change nothing the value counts.
//!
//! An unpaired transfer crosses the book's edge whatever the account counts.

use jiff::civil::Date;
use rust_decimal::Decimal;

use super::{Gaps, Input, close_on, to_base};
use crate::book::{self, Account, Kind, Transaction, TransferPairs};

/// The net external flow of `day`, positive for money arriving.
pub(super) fn flow_of(
    input: &Input<'_>,
    day: Date,
    pairs: &TransferPairs,
    gaps: &mut Gaps,
) -> Decimal {
    input
        .transactions
        .iter()
        .filter(|transaction| transaction.date == day)
        .filter_map(|transaction| external_flow(input, transaction, pairs, gaps))
        .sum()
}

/// The value `transaction` moves across the edge on its own day, in the base
/// currency, positive when it arrives; `None` when it moves nothing across or
/// its value is unknown.
pub(super) fn external_flow(
    input: &Input<'_>,
    transaction: &Transaction,
    pairs: &TransferPairs,
    gaps: &mut Gaps,
) -> Option<Decimal> {
    if matches!(transaction.kind, Kind::TransferIn | Kind::TransferOut) {
        if pairs.is_paired(transaction.id) {
            return None;
        }
        return transfer_value(input, transaction, transaction.date, gaps);
    }
    let account = account_of(input, transaction.account_id)?;
    let counted = account.counts_cash();
    let amount = match transaction.kind {
        Kind::Deposit | Kind::Withdrawal if counted => {
            book::cash_change(account, transaction).ok()?
        }
        // Cash the account gains is money the counted value never receives,
        // so it leaves; cash it spends arrived from outside.
        Kind::Buy | Kind::Sell | Kind::Dividend | Kind::Interest | Kind::Fee if !counted => {
            -book::cash_change(account, transaction).ok()?
        }
        _ => return None,
    };
    let Some(value) = to_base(
        input.market,
        amount,
        &account.currency,
        input.base_currency,
        transaction.date,
    ) else {
        gaps.currencies.insert(account.currency.clone());
        return None;
    };
    Some(value)
}

/// The external value of an unpaired transfer, in the base currency, positive
/// when units arrive.
///
/// A transfer in is valued at the price its row states, through its `fx_rate`
/// into the account's currency. A transfer out is valued at the day's close,
/// the value the valuation stopped holding; the engine ignores a stated price
/// for it too, so a move is never read as a return.
fn transfer_value(
    input: &Input<'_>,
    transaction: &Transaction,
    day: Date,
    gaps: &mut Gaps,
) -> Option<Decimal> {
    let quantity = transaction.quantity?;
    if transaction.kind == Kind::TransferOut {
        let instrument = transaction.instrument_id?;
        let Some(close) = close_on(input.market, instrument, day) else {
            gaps.instruments.insert(instrument);
            return None;
        };
        let Some(currency) = input.market.currencies.get(&instrument) else {
            gaps.instruments.insert(instrument);
            return None;
        };
        let Some(value) = to_base(
            input.market,
            quantity.checked_mul(close)?,
            currency,
            input.base_currency,
            day,
        ) else {
            gaps.currencies.insert(currency.clone());
            return None;
        };
        return Some(-value);
    }
    let price = transaction.price?;
    let account = account_of(input, transaction.account_id)?;
    let amount = quantity.checked_mul(price)?;
    let amount = if transaction.currency == account.currency {
        amount
    } else {
        let rate = transaction.fx_rate.filter(|rate| *rate > Decimal::ZERO);
        let Some(rate) = rate else {
            gaps.currencies.insert(transaction.currency.clone());
            return None;
        };
        amount.checked_mul(rate)?
    };
    let Some(value) = to_base(
        input.market,
        amount,
        &account.currency,
        input.base_currency,
        day,
    ) else {
        gaps.currencies.insert(account.currency.clone());
        return None;
    };
    Some(value)
}

/// The account a transaction belongs to.
pub(super) fn account_of<'i>(input: &'i Input<'_>, id: i64) -> Option<&'i Account> {
    input.accounts.iter().find(|account| account.id == id)
}
