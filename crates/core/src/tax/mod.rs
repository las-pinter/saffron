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
//! The book refuses an amount that overflows its own arithmetic; the estimate's
//! further multiplication by a percentage or a rate stays far inside the
//! decimal range for any book that read.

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

/// The rate a fund withholds on a profit unit, and a savings account on its
/// profit share.
fn account_withholding() -> Decimal {
    Decimal::new(30, 2)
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
    let mut target: Option<Report> = None;
    for year in first..=input.year {
        let frame = Frame {
            year,
            target: input.year,
            other: input.other_capital_income,
        };
        let report = year_of(
            &frame,
            &by_year.get(&year).cloned().unwrap_or_default(),
            &dividends.get(&year).cloned().unwrap_or_default(),
            &ost.get(&year).cloned().unwrap_or_default(),
            &mut pool,
            &mut principal,
        )?;
        if year == input.year {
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
    let gains: Decimal = sales
        .iter()
        .filter(|sale| sale.applied > Decimal::ZERO)
        .map(|sale| sale.applied)
        .sum();
    let year_losses: Decimal = sales
        .iter()
        .filter(|sale| sale.applied < Decimal::ZERO)
        .map(|sale| -sale.applied)
        .sum();
    let dividend_lines: Vec<DividendLine> = dividends
        .iter()
        .map(|dividend| dividend_line(dividend))
        .collect();
    let dividend_taxable: Decimal = dividend_lines.iter().map(|line| line.taxable).sum();
    let dividend_withheld: Decimal = dividend_lines.iter().map(|line| line.withheld).sum();
    let mut ost_lines = Vec::new();
    for event in ost {
        let line = ost_line(event, principal)?;
        ost_lines.push(line);
    }
    let ost_taxable: Decimal = ost_lines.iter().map(|line| line.taxable).sum();
    let ost_withheld: Decimal = ost_lines.iter().map(|line| line.withheld).sum();
    let ost_loss: Decimal = ost_lines.iter().map(|line| line.loss).sum();
    let year = frame.year;
    let target = frame.target;
    let other = if year == target {
        frame.other
    } else {
        Decimal::ZERO
    };
    // The other income is not this book's; it only places the band.
    let income = round(gains + dividend_taxable + ost_taxable);
    let losses = round(year_losses + ost_loss);
    pool.retain(|(from, _)| year - from <= 5);
    let carry_in = round(pool.iter().map(|(_, amount)| *amount).sum());
    let available = round(carry_in + losses);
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
        loss_carry_out: round(pool.iter().map(|(_, amount)| *amount).sum()),
        taxable_income: round(income - used),
        other_capital_income: round(other),
        tax: Decimal::ZERO,
        withheld: Decimal::ZERO,
        due: Decimal::ZERO,
    };
    if year == target {
        report.tax = round(tax_of(report.taxable_income, other));
        report.withheld = round(dividend_withheld + ost_withheld);
        report.due = round(report.tax - report.withheld);
    }
    Ok(report)
}

/// The sale lines of one year, with the small-disposal tests applied.
fn sales_of(disposals: &[&book::Disposal]) -> Result<Vec<Sale>, Error> {
    let mut sales = Vec::new();
    for disposal in disposals {
        sales.push(sale_line(disposal)?);
    }
    let gross: Decimal = sales.iter().map(|sale| sale.gross).sum();
    let purchase: Decimal = sales.iter().map(|sale| sale.actual_cost).sum();
    let exempt_gain = gross <= Decimal::new(1_000, 0);
    let exclude_loss = purchase <= Decimal::new(1_000, 0);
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
        let lot_gross = gross_unit * lot.quantity;
        let pct = if held_ten_years(lot.acquired, disposal.date) {
            Decimal::new(40, 2)
        } else {
            Decimal::new(20, 2)
        };
        let actual = lot.unit_cost * lot.quantity;
        let deemed = pct * lot_gross;
        let actual_gain = (net_unit - lot.unit_cost) * lot.quantity;
        let deemed_gain = lot_gross - deemed;
        actual_cost += actual;
        deemed_cost += deemed;
        if deemed_gain < actual_gain {
            gain += deemed_gain;
            deemed_taken = true;
        } else {
            gain += actual_gain;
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

fn dividend_line(dividend: &Dividend) -> DividendLine {
    let (taxable, withheld) = match dividend.source {
        DividendSource::FinnishListed => (
            dividend.gross * dividend_taxable_share(),
            dividend.gross * dividend_withholding(),
        ),
        DividendSource::ForeignListed => (dividend.gross * dividend_taxable_share(), Decimal::ZERO),
        DividendSource::Fund => (dividend.gross, dividend.gross * account_withholding()),
    };
    DividendLine {
        date: dividend.date,
        gross: round(dividend.gross),
        taxable: round(taxable),
        withheld: round(withheld),
        source: dividend.source,
    }
}

/// One equity savings account event, with the principal tracked per account.
fn ost_line(event: &OstEvent, principal: &mut BTreeMap<i64, Decimal>) -> Result<OstLine, Error> {
    let held = principal.entry(event.account_id).or_insert(Decimal::ZERO);
    let (taxable, withheld, loss) = match event.kind {
        OstKind::Deposit => {
            *held += event.amount;
            (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO)
        }
        OstKind::Withdrawal => {
            let profit = event.fair_value - *held;
            let taxable = if profit > Decimal::ZERO && event.fair_value > Decimal::ZERO {
                // A withdrawal cannot expose more profit than the account holds.
                (profit
                    .checked_div(event.fair_value)
                    .ok_or_else(|| Error::new("the account value does not divide"))?
                    * event.amount)
                    .min(profit)
            } else {
                Decimal::ZERO
            };
            *held = (*held - (event.amount - taxable)).max(Decimal::ZERO);
            (taxable, taxable * account_withholding(), Decimal::ZERO)
        }
        OstKind::Close => {
            let profit = event.fair_value - *held;
            *held = Decimal::ZERO;
            if profit > Decimal::ZERO {
                let withheld = profit * account_withholding();
                (profit, withheld, Decimal::ZERO)
            } else {
                (Decimal::ZERO, Decimal::ZERO, -profit)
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
fn tax_of(income: Decimal, other: Decimal) -> Decimal {
    if income <= Decimal::ZERO {
        return Decimal::ZERO;
    }
    let room = (band_limit() - other).max(Decimal::ZERO);
    let low = income.min(room);
    let high = income - low;
    low * rate_low() + high * rate_high()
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
