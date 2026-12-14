//! The Finnish capital-income estimate for one tax year (2026 rules).
//!
//! The arithmetic follows the Tax Administration's rules: capital income at 30%
//! up to 30,000 euro and 34% above; each sale's gain under the actual cost or
//! the deemed acquisition cost (20% of the sale price under ten years, 40% from
//! ten years), whichever deducts more; a listed company's dividend 85% taxable
//! with 15% exempt; a fund distribution taxable in full; an equity savings
//! account taxed only through the profit share of a withdrawal or its close; a
//! capital loss carried to the five following years, oldest first; and the
//! 1,000 euro small-disposal tests. Amounts arrive in euro; the server converts
//! each event at its own day's rate.
//!
//! Every multiplication and addition in this module is checked, so an amount
//! the book accepted cannot wrap when a percentage or a sum is applied to it;
//! the server's currency conversions are checked at their own boundary.

use jiff::civil::Date;
use rust_decimal::Decimal;
use std::collections::BTreeMap;

use crate::book;

mod types;

pub use types::*;

/// The capital-income threshold of the 30% band, in euro.
fn band_limit() -> Decimal {
    Decimal::new(30_000, 0)
}

/// The limit of the small-disposal tests, in euro.
fn small_disposal_limit() -> Decimal {
    Decimal::new(1_000, 0)
}

fn rate_low() -> Decimal {
    Decimal::new(30, 2)
}

fn rate_high() -> Decimal {
    Decimal::new(34, 2)
}

/// The rate at which a Finnish listed company withholds a dividend.
fn dividend_withholding() -> Decimal {
    Decimal::new(255, 3)
}

/// The taxable share of a qualifying dividend.
fn dividend_taxable_share() -> Decimal {
    Decimal::new(85, 2)
}

/// The contributed-cash limit of an equity savings account, in euro.
fn contribution_limit() -> Decimal {
    Decimal::new(100_000, 0)
}

/// The rate a fund withholds on a profit unit, and a savings account on its
/// profit share.
fn account_withholding() -> Decimal {
    Decimal::new(30, 2)
}

/// The refusal of an arithmetic step that leaves the decimal range.
fn overflow() -> Error {
    Error::new("an amount in the estimate overflows")
}

fn times(a: Decimal, b: Decimal) -> Result<Decimal, Error> {
    a.checked_mul(b).ok_or_else(overflow)
}

fn plus(a: Decimal, b: Decimal) -> Result<Decimal, Error> {
    a.checked_add(b).ok_or_else(overflow)
}

/// The sum of `values`, refused when it leaves the decimal range.
fn sum_of(values: impl IntoIterator<Item = Decimal>) -> Result<Decimal, Error> {
    values.into_iter().try_fold(Decimal::ZERO, plus)
}

/// The estimate for `input.year`, with the loss pool built from every earlier
/// year the input covers.
pub fn report(input: &Input<'_>) -> Result<Report, Error> {
    let mut by_year: BTreeMap<i32, Vec<&book::Disposal>> = BTreeMap::new();
    for disposal in input.disposals {
        by_year
            .entry(i32::from(disposal.date.year()))
            .or_default()
            .push(disposal);
    }
    let mut dividends: BTreeMap<i32, Vec<&Dividend>> = BTreeMap::new();
    for dividend in input.dividends {
        dividends
            .entry(i32::from(dividend.date.year()))
            .or_default()
            .push(dividend);
    }
    let mut ost: BTreeMap<i32, Vec<&OstEvent>> = BTreeMap::new();
    for event in input.ost {
        ost.entry(i32::from(event.date.year()))
            .or_default()
            .push(event);
    }
    let first = by_year
        .keys()
        .chain(dividends.keys())
        .chain(ost.keys())
        .copied()
        .min()
        .map_or(input.year, |earliest| earliest.min(input.year));
    let mut pool: Vec<(i32, Decimal)> = Vec::new();
    let mut principal: BTreeMap<i64, Decimal> = BTreeMap::new();
    let mut over_limit = false;
    let mut target: Option<Report> = None;
    for year in first..=input.year {
        let frame = Frame {
            year,
            target: input.year,
            other: input.other_capital_income,
        };
        let mut report = year_of(
            &frame,
            &by_year.get(&year).cloned().unwrap_or_default(),
            &dividends.get(&year).cloned().unwrap_or_default(),
            &ost.get(&year).cloned().unwrap_or_default(),
            &mut pool,
            &mut principal,
        )?;
        over_limit |= report.contribution_over_limit;
        if year == input.year {
            report.contribution_over_limit = over_limit;
            target = Some(report);
        }
    }
    target.ok_or_else(|| Error::new("the estimate covered no year"))
}

/// What one year of the walk knows.
#[derive(Debug, Clone, Copy)]
struct Frame {
    /// The year being computed.
    year: i32,
    /// The year the report is for.
    target: i32,
    /// The other capital income, which only the target year counts.
    other: Decimal,
}

/// One year of the estimate; the loss pool and the accounts' principal move
/// forward year by year.
fn year_of(
    frame: &Frame,
    disposals: &[&book::Disposal],
    dividends: &[&Dividend],
    ost: &[&OstEvent],
    pool: &mut Vec<(i32, Decimal)>,
    principal: &mut BTreeMap<i64, Decimal>,
) -> Result<Report, Error> {
    let sales = sales_of(disposals)?;
    let gains = sum_of(
        sales
            .iter()
            .filter(|sale| sale.applied > Decimal::ZERO)
            .map(|sale| sale.applied),
    )?;
    let year_losses = sum_of(
        sales
            .iter()
            .filter(|sale| sale.applied < Decimal::ZERO)
            .map(|sale| sale.applied.abs()),
    )?;
    let dividend_lines: Vec<DividendLine> = dividends
        .iter()
        .map(|dividend| dividend_line(dividend))
        .collect::<Result<_, _>>()?;
    let dividend_taxable = sum_of(dividend_lines.iter().map(|line| line.taxable))?;
    let dividend_withheld = sum_of(dividend_lines.iter().map(|line| line.withheld))?;
    let mut ost_lines = Vec::new();
    let mut contribution_over_limit = false;
    for event in ost {
        let line = ost_line(event, principal, &mut contribution_over_limit)?;
        ost_lines.push(line);
    }
    let ost_taxable = sum_of(ost_lines.iter().map(|line| line.taxable))?;
    let ost_withheld = sum_of(ost_lines.iter().map(|line| line.withheld))?;
    let ost_loss = sum_of(ost_lines.iter().map(|line| line.loss))?;
    let year = frame.year;
    let target = frame.target;
    let other = if year == target {
        frame.other
    } else {
        Decimal::ZERO
    };
    // The other income is not this book's; it only places the band.
    let income = round(plus(plus(gains, dividend_taxable)?, ost_taxable)?);
    let losses = round(plus(year_losses, ost_loss)?);
    pool.retain(|(from, _)| year - from <= 5);
    let carry_in = round(sum_of(pool.iter().map(|(_, amount)| *amount))?);
    let available = round(plus(carry_in, losses)?);
    let used = income.min(available);
    let from_pool = used.min(carry_in);
    let mut left = from_pool;
    *pool = consume(std::mem::take(pool), &mut left);
    let carry_year = round(losses - (used - from_pool));
    if carry_year > Decimal::ZERO {
        pool.push((year, carry_year));
    }
    let mut report = Report {
        year,
        sales,
        dividends: dividend_lines,
        ost: ost_lines,
        loss_carry_in: carry_in,
        gains: round(gains),
        losses,
        offset: round(used),
        loss_carry_out: round(sum_of(pool.iter().map(|(_, amount)| *amount))?),
        contribution_over_limit,
        taxable_income: round(income - used),
        other_capital_income: round(other),
        tax: Decimal::ZERO,
        withheld: Decimal::ZERO,
        due: Decimal::ZERO,
    };
    if year == target {
        report.tax = round(tax_of(report.taxable_income, other)?);
        report.withheld = round(plus(dividend_withheld, ost_withheld)?);
        report.due = round(report.tax - report.withheld);
    }
    Ok(report)
}

/// A hypothetical sale and what it would cost the year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Simulation {
    /// The sale as the estimate would read it.
    pub sale: Sale,
    /// The tax the sale would add to the year, after its bands and losses;
    /// negative when it lowers the year's tax.
    pub tax: Decimal,
    /// The small-disposal room before this sale, in euro.
    pub room_before: Decimal,
    /// The room left after it, floored at zero.
    pub room_after: Decimal,
    /// Whether the small-disposal tests leave the sale out of the year.
    pub excluded: bool,
}

/// What selling `sale` would do to `input`'s year.
///
/// The estimate is run twice, with and without the sale, so the tax is the
/// marginal one the year's bands and carried losses give it. `sale` must fall in
/// `input.year`; its `transaction_id` may be a sentinel, since nothing is
/// stored.
pub fn after_selling(input: &Input<'_>, sale: &book::Disposal) -> Result<Simulation, Error> {
    let before = report(input)?;
    let mut disposals: Vec<book::Disposal> = input.disposals.to_vec();
    disposals.push(sale.clone());
    let after = report(&Input {
        year: input.year,
        disposals: &disposals,
        dividends: input.dividends,
        ost: input.ost,
        other_capital_income: input.other_capital_income,
    })?;
    let line = after
        .sales
        .iter()
        .find(|line| line.transaction_id == sale.transaction_id && line.date == sale.date)
        .cloned()
        .ok_or_else(|| Error::new("the simulated sale is not in the year's estimate"))?;
    let limit = small_disposal_limit();
    let sold = sum_of(before.sales.iter().map(|line| line.gross))?;
    let room_before = (limit - sold).max(Decimal::ZERO);
    Ok(Simulation {
        tax: round(after.tax - before.tax),
        excluded: line.gain != Decimal::ZERO && line.applied == Decimal::ZERO,
        room_before: round(room_before),
        room_after: round((room_before - line.gross).max(Decimal::ZERO)),
        sale: line,
    })
}

/// The sale lines of one year, with the small-disposal tests applied.
fn sales_of(disposals: &[&book::Disposal]) -> Result<Vec<Sale>, Error> {
    let mut sales = Vec::new();
    for disposal in disposals {
        sales.push(sale_line(disposal)?);
    }
    let gross = sum_of(sales.iter().map(|sale| sale.gross))?;
    let purchase = sum_of(sales.iter().map(|sale| sale.actual_cost))?;
    let exempt_gain = gross <= small_disposal_limit();
    let exclude_loss = purchase <= small_disposal_limit();
    for sale in &mut sales {
        sale.applied = if (sale.gain > Decimal::ZERO && exempt_gain)
            || (sale.gain < Decimal::ZERO && exclude_loss)
        {
            Decimal::ZERO
        } else {
            sale.gain
        };
    }
    Ok(sales)
}

/// One sale: per lot, the better of the actual cost and the deemed cost.
fn sale_line(disposal: &book::Disposal) -> Result<Sale, Error> {
    let quantity = disposal.quantity;
    if quantity <= Decimal::ZERO {
        return Ok(Sale {
            transaction_id: disposal.transaction_id,
            instrument_id: disposal.instrument_id,
            date: disposal.date,
            gross: Decimal::ZERO,
            fee: round(disposal.fee),
            actual_cost: Decimal::ZERO,
            deemed_cost: Decimal::ZERO,
            gain: Decimal::ZERO,
            rule: Rule::Actual,
            applied: Decimal::ZERO,
        });
    }
    let gross_unit = disposal
        .gross
        .checked_div(quantity)
        .ok_or_else(|| Error::new("a sale's price does not divide"))?;
    let net_unit = (disposal.gross - disposal.fee)
        .checked_div(quantity)
        .ok_or_else(|| Error::new("a sale's proceeds do not divide"))?;
    let mut actual_cost = Decimal::ZERO;
    let mut deemed_cost = Decimal::ZERO;
    let mut gain = Decimal::ZERO;
    let mut actual_taken = false;
    let mut deemed_taken = false;
    for lot in &disposal.lots {
        let lot_gross = times(gross_unit, lot.quantity)?;
        let pct = if held_ten_years(lot.acquired, disposal.date) {
            Decimal::new(40, 2)
        } else {
            Decimal::new(20, 2)
        };
        let actual = times(lot.unit_cost, lot.quantity)?;
        let deemed = times(pct, lot_gross)?;
        let actual_gain = times(net_unit - lot.unit_cost, lot.quantity)?;
        let deemed_gain = lot_gross - deemed;
        actual_cost = plus(actual_cost, actual)?;
        deemed_cost = plus(deemed_cost, deemed)?;
        if deemed_gain < actual_gain {
            gain = plus(gain, deemed_gain)?;
            deemed_taken = true;
        } else {
            gain = plus(gain, actual_gain)?;
            actual_taken = true;
        }
    }
    let rule = match (actual_taken, deemed_taken) {
        (true, true) => Rule::Mixed,
        (false, true) => Rule::Deemed,
        _ => Rule::Actual,
    };
    Ok(Sale {
        transaction_id: disposal.transaction_id,
        instrument_id: disposal.instrument_id,
        date: disposal.date,
        gross: round(disposal.gross),
        fee: round(disposal.fee),
        actual_cost: round(actual_cost),
        deemed_cost: round(deemed_cost),
        gain: round(gain),
        rule,
        applied: Decimal::ZERO,
    })
}

/// Whether `acquired` is at least ten years before `sold`.
fn held_ten_years(acquired: Date, sold: Date) -> bool {
    acquired
        .checked_add(jiff::Span::new().years(10))
        .is_ok_and(|ten_years| ten_years <= sold)
}

fn dividend_line(dividend: &Dividend) -> Result<DividendLine, Error> {
    let (taxable, withheld) = match dividend.source {
        DividendSource::FinnishListed => (
            times(dividend.gross, dividend_taxable_share())?,
            times(dividend.gross, dividend_withholding())?,
        ),
        DividendSource::ForeignListed => (
            times(dividend.gross, dividend_taxable_share())?,
            Decimal::ZERO,
        ),
        DividendSource::Fund => (
            dividend.gross,
            times(dividend.gross, account_withholding())?,
        ),
    };
    Ok(DividendLine {
        date: dividend.date,
        gross: round(dividend.gross),
        taxable: round(taxable),
        withheld: round(withheld),
        source: dividend.source,
    })
}

/// One equity savings account event, with the principal tracked per account.
fn ost_line(
    event: &OstEvent,
    principal: &mut BTreeMap<i64, Decimal>,
    over_limit: &mut bool,
) -> Result<OstLine, Error> {
    let held = principal.entry(event.account_id).or_insert(Decimal::ZERO);
    let (taxable, withheld, loss) = match event.kind {
        OstKind::Deposit => {
            *held = plus(*held, event.amount)?;
            *over_limit |= *held > contribution_limit();
            (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO)
        }
        OstKind::Withdrawal => {
            let profit = event.fair_value - *held;
            let taxable = if profit > Decimal::ZERO && event.fair_value > Decimal::ZERO {
                // A withdrawal cannot expose more profit than the account holds.
                times(
                    profit
                        .checked_div(event.fair_value)
                        .ok_or_else(|| Error::new("the account value does not divide"))?,
                    event.amount,
                )?
                .min(profit)
            } else {
                Decimal::ZERO
            };
            *held = (*held - (event.amount - taxable)).max(Decimal::ZERO);
            (
                taxable,
                times(taxable, account_withholding())?,
                Decimal::ZERO,
            )
        }
        OstKind::Close => {
            let profit = event.fair_value - *held;
            *held = Decimal::ZERO;
            if profit > Decimal::ZERO {
                let withheld = times(profit, account_withholding())?;
                (profit, withheld, Decimal::ZERO)
            } else {
                (Decimal::ZERO, Decimal::ZERO, profit.abs())
            }
        }
    };
    Ok(OstLine {
        account_id: event.account_id,
        date: event.date,
        kind: event.kind,
        amount: round(event.amount),
        fair_value: round(event.fair_value),
        taxable: round(taxable),
        withheld: round(withheld),
        loss: round(loss),
    })
}

/// The tax on `income` of the year, with `other` counted before it.
fn tax_of(income: Decimal, other: Decimal) -> Result<Decimal, Error> {
    if income <= Decimal::ZERO {
        return Ok(Decimal::ZERO);
    }
    let room = (band_limit() - other).max(Decimal::ZERO);
    let low = income.min(room);
    let high = income - low;
    plus(times(low, rate_low())?, times(high, rate_high())?)
}

/// Spends `left` from the oldest pool entries first, and returns what remains.
fn consume(mut pool: Vec<(i32, Decimal)>, left: &mut Decimal) -> Vec<(i32, Decimal)> {
    for (_, amount) in &mut pool {
        if *left <= Decimal::ZERO {
            break;
        }
        let take = (*amount).min(*left);
        *amount -= take;
        *left -= take;
    }
    pool.retain(|(_, amount)| *amount > Decimal::ZERO);
    pool
}

fn round(value: Decimal) -> Decimal {
    value.round_dp(2)
}
