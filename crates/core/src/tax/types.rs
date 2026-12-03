//! The data the tax estimate reads and answers with.
//!
//! Amounts are in euro. The engine lives in [`super`].

use std::fmt;

use jiff::civil::Date;
use rust_decimal::Decimal;

use crate::book;

/// A rule this estimate cannot apply to the input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    message: String,
}

impl Error {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

/// Where a dividend comes from, which decides its taxable share and who
/// withholds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DividendSource {
    /// A Finnish listed company: 85% taxable, 25.5% withheld.
    FinnishListed,
    /// A listed company of a treaty country: 85% taxable, nothing withheld in
    /// Finland and no source withholding known to the book.
    ForeignListed,
    /// A fund or ETF distribution: capital income in full, 30% withheld.
    Fund,
}

/// One dividend or fund distribution, in the base currency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dividend {
    /// The day it was paid.
    pub date: Date,
    /// The gross amount.
    pub gross: Decimal,
    /// Where it comes from.
    pub source: DividendSource,
}

/// What an equity savings account event did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OstKind {
    /// Cash contributed; it raises the principal.
    Deposit,
    /// Cash taken out; part of it is taxed as profit.
    Withdrawal,
    /// The account closed; its remaining profit or loss is realized.
    Close,
}

/// One equity savings account event, in the base currency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OstEvent {
    /// The account.
    pub account_id: i64,
    /// The day it happened.
    pub date: Date,
    /// The row's order within its day; a close comes last.
    pub order: i64,
    /// What it did.
    pub kind: OstKind,
    /// The cash moved; zero for a close.
    pub amount: Decimal,
    /// The account's fair value just before the event.
    pub fair_value: Decimal,
}

/// The input of the estimate: the whole history, in the base currency.
#[derive(Debug, Clone)]
pub struct Input<'a> {
    /// The year to report.
    pub year: i32,
    /// Every sale the book holds, oldest year first.
    pub disposals: &'a [book::Disposal],
    /// Every dividend and distribution.
    pub dividends: &'a [Dividend],
    /// Every equity savings account event.
    pub ost: &'a [OstEvent],
    /// The year's other capital income, which decides where the 34% band
    /// starts; zero when the caller does not know it.
    pub other_capital_income: Decimal,
}

/// Which deduction a sale used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// The actual cost, fees included.
    Actual,
    /// The deemed acquisition cost.
    Deemed,
    /// Some lots on one and some on the other.
    Mixed,
}

/// One sale, with the deductions it was offered and the one it took.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sale {
    /// The stored transaction.
    pub transaction_id: i64,
    /// The security sold.
    pub instrument_id: i64,
    /// The day of the sale.
    pub date: Date,
    /// What the sale was worth before its fee.
    pub gross: Decimal,
    /// The fee the sale was charged; the actual-cost path deducts it, the
    /// deemed path does not.
    pub fee: Decimal,
    /// The actual cost of the units sold.
    pub actual_cost: Decimal,
    /// The deemed acquisition cost of the units sold.
    pub deemed_cost: Decimal,
    /// The gain under the better deduction; negative for a loss.
    pub gain: Decimal,
    /// Which deduction it took.
    pub rule: Rule,
    /// What the year counts after the small-disposal tests; zero when one
    /// excludes the sale.
    pub applied: Decimal,
}

/// One dividend line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DividendLine {
    /// The day it was paid.
    pub date: Date,
    /// The gross amount.
    pub gross: Decimal,
    /// The share that is taxable capital income.
    pub taxable: Decimal,
    /// What was withheld in Finland.
    pub withheld: Decimal,
    /// Where it comes from.
    pub source: DividendSource,
}

/// One equity savings account event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OstLine {
    /// The account.
    pub account_id: i64,
    /// The day it happened.
    pub date: Date,
    /// What it did.
    pub kind: OstKind,
    /// The cash moved.
    pub amount: Decimal,
    /// The fair value just before the event.
    pub fair_value: Decimal,
    /// The taxable profit share.
    pub taxable: Decimal,
    /// What the provider withheld; nothing for a closing loss.
    pub withheld: Decimal,
    /// The loss realized by a close, deductible from capital income.
    pub loss: Decimal,
}

/// The year's estimate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// The year.
    pub year: i32,
    /// The sales, oldest first.
    pub sales: Vec<Sale>,
    /// The dividends and distributions, oldest first.
    pub dividends: Vec<DividendLine>,
    /// The equity savings account events, oldest first.
    pub ost: Vec<OstLine>,
    /// Losses carried in from the five earlier years.
    pub loss_carry_in: Decimal,
    /// The gains the year counts.
    pub gains: Decimal,
    /// The losses the year makes available to deduct.
    pub losses: Decimal,
    /// What the gains and losses absorb altogether.
    pub offset: Decimal,
    /// What carries to the next years.
    pub loss_carry_out: Decimal,
    /// Whether an equity savings account's contributed cash passed 100,000 euro
    /// in any year up to this one.
    pub contribution_over_limit: bool,
    /// The taxable capital income after losses.
    pub taxable_income: Decimal,
    /// The other capital income the caller named.
    pub other_capital_income: Decimal,
    /// The tax on the year's capital income.
    pub tax: Decimal,
    /// The tax already withheld on the year's income.
    pub withheld: Decimal,
    /// The tax still to pay (or a refund, when negative).
    pub due: Decimal,
}
