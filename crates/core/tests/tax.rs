//! The tax estimate against hand-solved Finnish examples, asserted to the cent:
//! the deemed acquisition cost at its twenty and forty percent, the 85/15
//! dividend split, the bands, the small-disposal tests, the loss pool, and the
//! equity savings account's profit share.

use std::str::FromStr;

use jiff::civil::Date;
use rust_decimal::Decimal;
use saffron_core::book::{self, Account, AccountKind, Kind, Transaction};
use saffron_core::tax::{self, Dividend, DividendSource, OstEvent, OstKind, Rule};

const EUR: &str = "EUR";

fn dec(text: &str) -> Decimal {
    Decimal::from_str(text).expect("a decimal fixture")
}

fn date(text: &str) -> Date {
    text.parse().expect("a date fixture")
}

fn account(id: i64, kind: AccountKind) -> Account {
    Account {
        id,
        kind,
        currency: EUR.to_owned(),
    }
}

fn transaction(
    id: i64,
    account: i64,
    instrument: Option<i64>,
    kind: Kind,
    day: &str,
) -> Transaction {
    Transaction {
        id,
        account_id: account,
        instrument_id: instrument,
        kind,
        date: date(day),
        quantity: None,
        price: None,
        amount: None,
        fee: Decimal::ZERO,
        currency: EUR.to_owned(),
        fx_rate: None,
    }
}

fn buy(id: i64, day: &str, quantity: &str, price: &str, fee: &str) -> Transaction {
    Transaction {
        quantity: Some(dec(quantity)),
        price: Some(dec(price)),
        fee: dec(fee),
        ..transaction(id, 1, Some(100), Kind::Buy, day)
    }
}

fn sell(id: i64, day: &str, quantity: &str, price: &str, fee: &str) -> Transaction {
    Transaction {
        quantity: Some(dec(quantity)),
        price: Some(dec(price)),
        fee: dec(fee),
        ..transaction(id, 1, Some(100), Kind::Sell, day)
    }
}

fn estimate(
    transactions: &[Transaction],
    dividends: &[Dividend],
    ost: &[OstEvent],
    year: i32,
    other: &str,
) -> tax::Report {
    let accounts = [
        account(1, AccountKind::BookEntry),
        account(2, AccountKind::EquitySavings),
    ];
    let (_, disposals) = book::read_with_disposals(&accounts, transactions).expect("a valid book");
    tax::report(&tax::Input {
        year,
        disposals: &disposals,
        dividends,
        ost,
        other_capital_income: dec(other),
    })
    .expect("an estimate")
}

fn dividend(day: &str, gross: &str, source: DividendSource) -> Dividend {
    Dividend {
        date: date(day),
        gross: dec(gross),
        source,
    }
}

#[test]
fn a_fifo_sale_takes_the_actual_cost_when_it_is_larger() {
    let transactions = [
        buy(1, "2020-01-10", "100", "10", "5"),
        buy(2, "2021-03-01", "50", "14", "5"),
        sell(3, "2026-05-10", "120", "20", "12"),
    ];
    let report = estimate(&transactions, &[], &[], 2026, "0");
    let sale = &report.sales[0];
    assert_eq!(sale.gross, dec("2400.00"));
    assert_eq!(sale.actual_cost, dec("1287.00"));
    assert_eq!(sale.deemed_cost, dec("480.00"));
    assert_eq!(sale.gain, dec("1101.00"));
    assert_eq!(sale.rule, Rule::Actual);
    assert_eq!(report.taxable_income, dec("1101.00"));
    assert_eq!(report.tax, dec("330.30"));
    assert_eq!(report.due, dec("330.30"));
}

#[test]
fn a_ten_year_holding_makes_the_deemed_cost_win() {
    let transactions = [
        buy(1, "2015-06-01", "100", "5", "5"),
        sell(2, "2026-05-10", "100", "20", "10"),
    ];
    let report = estimate(&transactions, &[], &[], 2026, "0");
    let sale = &report.sales[0];
    assert_eq!(sale.actual_cost, dec("505.00"));
    assert_eq!(sale.deemed_cost, dec("800.00"));
    assert_eq!(sale.gain, dec("1200.00"));
    assert_eq!(sale.rule, Rule::Deemed);
    assert_eq!(report.tax, dec("360.00"));
}

#[test]
fn lots_of_one_sale_may_take_different_deductions() {
    let transactions = [
        buy(1, "2010-01-01", "10", "99", "0"),
        buy(2, "2020-01-01", "10", "10", "0"),
        sell(3, "2026-05-10", "20", "100", "0"),
    ];
    let report = estimate(&transactions, &[], &[], 2026, "0");
    let sale = &report.sales[0];
    assert_eq!(sale.actual_cost, dec("1090.00"));
    assert_eq!(sale.deemed_cost, dec("600.00"));
    assert_eq!(sale.gain, dec("810.00"));
    assert_eq!(sale.rule, Rule::Mixed);
    assert_eq!(report.tax, dec("243.00"));
}

#[test]
fn a_loss_offsets_the_next_years_gain() {
    let transactions = [
        buy(1, "2025-01-10", "100", "12", "0"),
        sell(2, "2026-02-01", "100", "9", "0"),
        buy(3, "2026-06-01", "100", "10", "0"),
        sell(4, "2027-03-01", "100", "20", "0"),
    ];
    let loss_year = estimate(&transactions, &[], &[], 2026, "0");
    assert_eq!(loss_year.losses, dec("300.00"));
    assert_eq!(loss_year.taxable_income, dec("0.00"));
    assert_eq!(loss_year.loss_carry_out, dec("300.00"));
    let gain_year = estimate(&transactions, &[], &[], 2027, "0");
    assert_eq!(gain_year.gains, dec("1000.00"));
    assert_eq!(gain_year.loss_carry_in, dec("300.00"));
    assert_eq!(gain_year.offset, dec("300.00"));
    assert_eq!(gain_year.taxable_income, dec("700.00"));
    assert_eq!(gain_year.tax, dec("210.00"));
}

#[test]
fn small_disposals_exempt_the_years_gains() {
    let transactions = [
        buy(1, "2025-01-10", "10", "10", "0"),
        sell(2, "2026-02-01", "10", "90", "0"),
    ];
    let report = estimate(&transactions, &[], &[], 2026, "0");
    // The deemed cost (20% x 900 = 180) beats the actual gain of 800.
    assert_eq!(report.sales[0].gain, dec("720.00"));
    assert_eq!(report.sales[0].applied, dec("0.00"));
    assert_eq!(report.gains, dec("0.00"));
    assert_eq!(report.tax, dec("0.00"));
}

#[test]
fn a_small_loss_with_a_small_purchase_price_is_not_deductible() {
    let transactions = [
        buy(1, "2025-01-10", "10", "100", "0"),
        sell(2, "2026-02-01", "10", "90", "0"),
    ];
    let report = estimate(&transactions, &[], &[], 2026, "0");
    assert_eq!(report.sales[0].gain, dec("-100.00"));
    assert_eq!(report.sales[0].applied, dec("0.00"));
    assert_eq!(report.losses, dec("0.00"));
    assert_eq!(report.taxable_income, dec("0.00"));
}

#[test]
fn the_34_percent_band_counts_the_other_income_first() {
    let dividends = [dividend(
        "2026-06-01",
        "1000",
        DividendSource::FinnishListed,
    )];
    let report = estimate(&[], &dividends, &[], 2026, "35000");
    assert_eq!(report.dividends[0].taxable, dec("850.00"));
    assert_eq!(report.dividends[0].withheld, dec("255.00"));
    assert_eq!(report.taxable_income, dec("850.00"));
    assert_eq!(report.other_capital_income, dec("35000.00"));
    assert_eq!(report.tax, dec("289.00"));
    assert_eq!(report.due, dec("34.00"));
}

#[test]
fn a_foreign_dividend_counts_the_split_but_credits_nothing() {
    let dividends = [dividend(
        "2026-06-01",
        "1000",
        DividendSource::ForeignListed,
    )];
    let report = estimate(&[], &dividends, &[], 2026, "0");
    assert_eq!(report.dividends[0].taxable, dec("850.00"));
    assert_eq!(report.dividends[0].withheld, dec("0.00"));
    assert_eq!(report.tax, dec("255.00"));
    assert_eq!(report.due, dec("255.00"));
}

#[test]
fn a_fund_distribution_is_capital_income_in_full() {
    let dividends = [dividend("2026-06-01", "200", DividendSource::Fund)];
    let report = estimate(&[], &dividends, &[], 2026, "0");
    assert_eq!(report.dividends[0].taxable, dec("200.00"));
    assert_eq!(report.dividends[0].withheld, dec("60.00"));
    assert_eq!(report.tax, dec("60.00"));
    assert_eq!(report.due, dec("0.00"));
}

#[test]
fn an_equity_savings_withdrawal_taxes_the_profit_share() {
    let ost = [
        OstEvent {
            account_id: 2,
            date: date("2020-01-01"),
            order: 1,
            kind: OstKind::Deposit,
            amount: dec("10000"),
            fair_value: dec("0"),
        },
        OstEvent {
            account_id: 2,
            date: date("2026-06-01"),
            order: 2,
            kind: OstKind::Withdrawal,
            amount: dec("1500"),
            fair_value: dec("15000"),
        },
        OstEvent {
            account_id: 2,
            date: date("2026-09-01"),
            order: 3,
            kind: OstKind::Withdrawal,
            amount: dec("1350"),
            fair_value: dec("13500"),
        },
    ];
    let report = estimate(&[], &[], &ost, 2026, "0");
    assert_eq!(report.ost[0].taxable, dec("500.00"));
    assert_eq!(report.ost[0].withheld, dec("150.00"));
    assert_eq!(report.ost[1].taxable, dec("450.00"));
    assert_eq!(report.ost[1].withheld, dec("135.00"));
    assert_eq!(report.taxable_income, dec("950.00"));
    assert_eq!(report.tax, dec("285.00"));
    assert_eq!(report.withheld, dec("285.00"));
    assert_eq!(report.due, dec("0.00"));
}

#[test]
fn closing_an_equity_savings_account_with_a_loss_deducts_it() {
    let ost = [
        OstEvent {
            account_id: 2,
            date: date("2020-01-01"),
            order: 1,
            kind: OstKind::Deposit,
            amount: dec("10000"),
            fair_value: dec("0"),
        },
        OstEvent {
            account_id: 2,
            date: date("2026-06-01"),
            order: 4,
            kind: OstKind::Close,
            amount: dec("0"),
            fair_value: dec("9000"),
        },
    ];
    let report = estimate(&[], &[], &ost, 2026, "0");
    assert_eq!(report.ost[0].loss, dec("1000.00"));
    assert_eq!(report.losses, dec("1000.00"));
    assert_eq!(report.taxable_income, dec("0.00"));
    assert_eq!(report.loss_carry_out, dec("1000.00"));
}

#[test]
fn closing_an_equity_savings_account_with_a_profit_taxes_it() {
    let ost = [
        OstEvent {
            account_id: 2,
            date: date("2020-01-01"),
            order: 1,
            kind: OstKind::Deposit,
            amount: dec("10000"),
            fair_value: dec("0"),
        },
        OstEvent {
            account_id: 2,
            date: date("2026-06-01"),
            order: 4,
            kind: OstKind::Close,
            amount: dec("0"),
            fair_value: dec("12000"),
        },
    ];
    let report = estimate(&[], &[], &ost, 2026, "0");
    assert_eq!(report.ost[0].taxable, dec("2000.00"));
    assert_eq!(report.tax, dec("600.00"));
    assert_eq!(report.withheld, dec("600.00"));
    assert_eq!(report.due, dec("0.00"));
}

#[test]
fn a_loss_is_usable_in_its_fifth_following_year() {
    let transactions = [
        buy(1, "2024-01-10", "100", "12", "0"),
        sell(2, "2025-02-01", "100", "9", "0"),
        buy(3, "2029-01-10", "100", "10", "0"),
        sell(4, "2030-02-01", "100", "40", "0"),
    ];
    let report = estimate(&transactions, &[], &[], 2030, "0");
    assert_eq!(report.loss_carry_in, dec("300.00"));
    assert_eq!(report.taxable_income, dec("2700.00"));
    assert_eq!(report.tax, dec("810.00"));
}

#[test]
fn a_loss_expires_after_its_fifth_following_year() {
    let transactions = [
        buy(1, "2024-01-10", "100", "12", "0"),
        sell(2, "2025-02-01", "100", "9", "0"),
        buy(3, "2030-01-10", "100", "10", "0"),
        sell(4, "2031-02-01", "100", "40", "0"),
    ];
    let report = estimate(&transactions, &[], &[], 2031, "0");
    assert_eq!(report.loss_carry_in, dec("0.00"));
    assert_eq!(report.taxable_income, dec("3000.00"));
    assert_eq!(report.tax, dec("900.00"));
}

#[test]
fn a_loss_offsets_the_years_dividend_after_its_gain() {
    let transactions = [
        buy(1, "2025-01-10", "100", "12", "0"),
        sell(2, "2026-02-01", "100", "17", "0"),
        buy(3, "2025-02-01", "100", "50", "0"),
        sell(4, "2026-03-01", "100", "40", "0"),
    ];
    let dividends = [dividend(
        "2026-06-01",
        "1000",
        DividendSource::FinnishListed,
    )];
    let report = estimate(&transactions, &dividends, &[], 2026, "0");
    assert_eq!(report.gains, dec("500.00"));
    assert_eq!(report.losses, dec("1000.00"));
    assert_eq!(report.offset, dec("1000.00"));
    assert_eq!(report.taxable_income, dec("350.00"));
    assert_eq!(report.tax, dec("105.00"));
    assert_eq!(report.withheld, dec("255.00"));
    assert_eq!(report.due, dec("-150.00"));
}

#[test]
fn a_withdrawal_cannot_expose_more_profit_than_the_account_holds() {
    let ost = [
        OstEvent {
            account_id: 2,
            date: date("2020-01-01"),
            order: 1,
            kind: OstKind::Deposit,
            amount: dec("500"),
            fair_value: dec("0"),
        },
        OstEvent {
            account_id: 2,
            date: date("2026-06-01"),
            order: 2,
            kind: OstKind::Withdrawal,
            amount: dec("2000"),
            fair_value: dec("1000"),
        },
    ];
    let report = estimate(&[], &[], &ost, 2026, "0");
    assert_eq!(report.ost[0].taxable, dec("500.00"));
}

#[test]
fn a_net_loss_carries_after_covering_the_years_gains() {
    let transactions = [
        buy(1, "2025-01-10", "100", "10", "0"),
        sell(2, "2026-02-01", "100", "18", "0"),
        buy(3, "2025-02-01", "100", "50", "0"),
        sell(4, "2026-03-01", "100", "38", "0"),
    ];
    let report = estimate(&transactions, &[], &[], 2026, "0");
    assert_eq!(report.gains, dec("800.00"));
    assert_eq!(report.losses, dec("1200.00"));
    assert_eq!(report.offset, dec("800.00"));
    assert_eq!(report.taxable_income, dec("0.00"));
    assert_eq!(report.tax, dec("0.00"));
    assert_eq!(report.loss_carry_out, dec("400.00"));
}

#[test]
fn an_amount_past_the_decimal_range_is_an_error() {
    let max = Decimal::MAX;
    let disposal = book::Disposal {
        transaction_id: 1,
        account_id: 1,
        instrument_id: 100,
        date: date("2026-05-10"),
        quantity: dec("2"),
        gross: max,
        fee: Decimal::ZERO,
        lots: vec![
            book::DisposalLot {
                acquired: date("2020-01-01"),
                quantity: Decimal::ONE,
                unit_cost: max,
            },
            book::DisposalLot {
                acquired: date("2020-01-01"),
                quantity: Decimal::ONE,
                unit_cost: max,
            },
        ],
    };
    let error = tax::report(&tax::Input {
        year: 2026,
        disposals: &[disposal],
        dividends: &[],
        ost: &[],
        other_capital_income: Decimal::ZERO,
    })
    .expect_err("two lots at the decimal maximum overflow");
    assert!(error.to_string().contains("overflows"), "{error}");
}
