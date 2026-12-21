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
        tracks_cash: true,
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

#[test]
fn a_sale_that_passes_the_room_is_taxed_with_the_stored_sale() {
    let transactions = [
        buy(1, "2025-01-10", "10", "50", "0"),
        sell(2, "2026-02-01", "6", "100", "0"),
    ];
    let accounts = [account(1, AccountKind::BookEntry)];
    let (_, disposals) = book::read_with_disposals(&accounts, &transactions).expect("a book");
    let input = tax::Input {
        year: 2026,
        disposals: &disposals,
        dividends: &[],
        ost: &[],
        other_capital_income: Decimal::ZERO,
    };
    let sale = book::Disposal {
        transaction_id: 99,
        account_id: 1,
        instrument_id: 100,
        date: date("2026-03-01"),
        quantity: dec("6"),
        gross: dec("600"),
        fee: Decimal::ZERO,
        lots: vec![book::DisposalLot {
            acquired: date("2025-01-10"),
            quantity: dec("6"),
            unit_cost: dec("50"),
        }],
    };

    let simulation = tax::after_selling(&input, &sale).expect("a simulation");

    assert_eq!(simulation.room_before, dec("400"));
    assert_eq!(simulation.room_after, Decimal::ZERO);
    // The stored 600 was exempt alone; with the simulated 600 the year passes
    // 1,000, so both sales are taxed: 300 + 300 of gains at 30%.
    assert_eq!(simulation.sale.gain, dec("300"));
    assert_eq!(simulation.sale.rule, Rule::Actual);
    assert!(!simulation.excluded);
    assert_eq!(simulation.tax, dec("180"));
}

#[test]
fn a_gain_that_stays_under_the_room_is_excluded() {
    let transactions = [buy(1, "2025-01-10", "10", "50", "0")];
    let accounts = [account(1, AccountKind::BookEntry)];
    let (_, disposals) = book::read_with_disposals(&accounts, &transactions).expect("a book");
    let input = tax::Input {
        year: 2026,
        disposals: &disposals,
        dividends: &[],
        ost: &[],
        other_capital_income: Decimal::ZERO,
    };
    let sale = book::Disposal {
        transaction_id: 99,
        account_id: 1,
        instrument_id: 100,
        date: date("2026-03-01"),
        quantity: dec("5"),
        gross: dec("500"),
        fee: Decimal::ZERO,
        lots: vec![book::DisposalLot {
            acquired: date("2025-01-10"),
            quantity: dec("5"),
            unit_cost: dec("50"),
        }],
    };

    let simulation = tax::after_selling(&input, &sale).expect("a simulation");

    assert!(simulation.excluded, "a gain under 1,000 is exempt");
    assert_eq!(simulation.tax, Decimal::ZERO);
    assert_eq!(simulation.room_before, dec("1000"));
    assert_eq!(simulation.room_after, dec("500"));
}

#[test]
fn the_deemed_cost_wins_when_it_deducts_more() {
    let transactions = [buy(1, "2025-01-10", "10", "900", "0")];
    let accounts = [account(1, AccountKind::BookEntry)];
    let (_, disposals) = book::read_with_disposals(&accounts, &transactions).expect("a book");
    let input = tax::Input {
        year: 2026,
        disposals: &disposals,
        dividends: &[],
        ost: &[],
        other_capital_income: Decimal::ZERO,
    };
    // Two thousand euros of proceeds from a lot bought eleven years earlier:
    // the deemed forty percent, 800, deducts more than the 360 actual cost, so
    // the deemed cost wins and the gain is 1,200.
    let sale = book::Disposal {
        transaction_id: 99,
        account_id: 1,
        instrument_id: 100,
        date: date("2026-03-01"),
        quantity: dec("2"),
        gross: dec("2000"),
        fee: Decimal::ZERO,
        lots: vec![book::DisposalLot {
            acquired: date("2015-01-10"),
            quantity: dec("2"),
            unit_cost: dec("180"),
        }],
    };

    let simulation = tax::after_selling(&input, &sale).expect("a simulation");

    // Eleven years held: forty percent of 2,000 is 800, more than the 360
    // actual cost, so the deemed cost wins.
    assert_eq!(simulation.sale.deemed_cost, dec("800"));
    assert_eq!(simulation.sale.rule, Rule::Deemed);
    assert_eq!(simulation.sale.gain, dec("1200"));
    // The sale passes the 1,000 euro limit, so the 1,200 gain pays 30% alone.
    assert!(!simulation.excluded);
    assert_eq!(simulation.tax, dec("360"));
}

#[test]
fn a_loss_sale_lowers_the_years_tax() {
    let stored = book::Disposal {
        transaction_id: 1,
        account_id: 1,
        instrument_id: 100,
        date: date("2026-02-01"),
        quantity: dec("1"),
        gross: dec("2000"),
        fee: Decimal::ZERO,
        lots: vec![book::DisposalLot {
            acquired: date("2025-01-10"),
            quantity: dec("1"),
            unit_cost: dec("1000"),
        }],
    };
    let disposals = [stored];
    let input = tax::Input {
        year: 2026,
        disposals: &disposals,
        dividends: &[],
        ost: &[],
        other_capital_income: Decimal::ZERO,
    };
    let sale = book::Disposal {
        transaction_id: 99,
        account_id: 1,
        instrument_id: 100,
        date: date("2026-03-01"),
        quantity: dec("1"),
        gross: dec("600"),
        fee: Decimal::ZERO,
        lots: vec![book::DisposalLot {
            acquired: date("2025-06-01"),
            quantity: dec("1"),
            unit_cost: dec("1000"),
        }],
    };

    let simulation = tax::after_selling(&input, &sale).expect("a simulation");

    // The stored 1,000 gain pays 300 alone; with the 400 loss, 600 is taxed
    // at 30%, so the sale lowers the year's tax by 120.
    assert!(!simulation.excluded);
    assert_eq!(simulation.tax, dec("-120"));
}

#[test]
fn a_carried_loss_lowers_the_marginal_tax() {
    // A 2024 loss of 1,000 sits in the pool when the 2026 sale is priced.
    let earlier = book::Disposal {
        transaction_id: 1,
        account_id: 1,
        instrument_id: 100,
        date: date("2024-05-01"),
        quantity: dec("1"),
        gross: dec("4000"),
        fee: Decimal::ZERO,
        lots: vec![book::DisposalLot {
            acquired: date("2023-01-10"),
            quantity: dec("1"),
            unit_cost: dec("5000"),
        }],
    };
    let disposals = [earlier];
    let input = tax::Input {
        year: 2026,
        disposals: &disposals,
        dividends: &[],
        ost: &[],
        other_capital_income: Decimal::ZERO,
    };
    let sale = book::Disposal {
        transaction_id: 99,
        account_id: 1,
        instrument_id: 100,
        date: date("2026-03-01"),
        quantity: dec("1"),
        gross: dec("2000"),
        fee: Decimal::ZERO,
        lots: vec![book::DisposalLot {
            acquired: date("2025-01-10"),
            quantity: dec("1"),
            unit_cost: dec("800"),
        }],
    };

    let simulation = tax::after_selling(&input, &sale).expect("a simulation");

    // All but 200 of the 1,200 gain is absorbed by the pooled loss.
    assert_eq!(simulation.sale.gain, dec("1200"));
    assert_eq!(simulation.tax, dec("60"));
}
