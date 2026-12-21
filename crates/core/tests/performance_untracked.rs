//! Performance of an account whose cash does not count in the value.
//!
//! Such an account's value is its holdings. A buy is money put in, a sale
//! money taken out, income is paid out as return, and a standalone fee is money
//! put in that the value never receives. Its deposits and withdrawals change
//! nothing. The expected figures are worked out by hand in each test.

use std::collections::BTreeMap;
use std::str::FromStr;

use jiff::civil::Date;
use rust_decimal::Decimal;
use saffron_core::{
    book::{Account, AccountKind, Kind, Transaction},
    performance::{Close, Input, InstrumentInfo, Market, Report, read},
};

const EUR: &str = "EUR";
const USD: &str = "USD";
const STOCK: i64 = 1;
const US_STOCK: i64 = 2;
const BROKER: i64 = 1;
const SAVINGS: i64 = 2;

fn dec(text: &str) -> Decimal {
    Decimal::from_str(text).expect("a decimal fixture")
}

fn date(text: &str) -> Date {
    text.parse().expect("a date fixture")
}

fn broker(tracks_cash: bool) -> Account {
    Account {
        id: BROKER,
        kind: AccountKind::BookEntry,
        currency: EUR.to_owned(),
        tracks_cash,
    }
}

fn row(id: i64, kind: Kind, day: &str) -> Transaction {
    Transaction {
        id,
        account_id: BROKER,
        instrument_id: None,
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

fn trade(id: i64, kind: Kind, day: &str, quantity: &str, price: &str, fee: &str) -> Transaction {
    Transaction {
        instrument_id: Some(STOCK),
        quantity: Some(dec(quantity)),
        price: Some(dec(price)),
        fee: dec(fee),
        ..row(id, kind, day)
    }
}

fn money(id: i64, kind: Kind, day: &str, amount: &str) -> Transaction {
    Transaction {
        amount: Some(dec(amount)),
        ..row(id, kind, day)
    }
}

/// 10 units at 100 with a fee of 5 on Monday 2026-01-05.
fn first_buy() -> Transaction {
    trade(1, Kind::Buy, "2026-01-05", "10", "100", "5")
}

/// The stock closes at 100, 110, 110, and 121 from Monday to Thursday.
fn market() -> Market {
    let mut market = Market::default();
    market.prices.insert(
        STOCK,
        [
            ("2026-01-05", "100"),
            ("2026-01-06", "110"),
            ("2026-01-07", "110"),
            ("2026-01-08", "121"),
        ]
        .iter()
        .map(|(day, value)| Close {
            date: date(day),
            value: dec(value),
        })
        .collect(),
    );
    market.prices.insert(
        US_STOCK,
        vec![Close {
            date: date("2026-01-05"),
            value: dec("100"),
        }],
    );
    market.currencies.insert(STOCK, EUR.to_owned());
    market.currencies.insert(US_STOCK, USD.to_owned());
    market
        .fx
        .push((date("2026-01-02"), [(USD.to_owned(), dec("1.25"))].into()));
    market
}

fn report(accounts: &[Account], transactions: &[Transaction], from: &str, to: &str) -> Report {
    let market = market();
    let instruments: BTreeMap<i64, InstrumentInfo> = [(
        STOCK,
        InstrumentInfo {
            asset_class: "equity".to_owned(),
            region: "europe".to_owned(),
        },
    )]
    .into();
    read(&Input {
        accounts,
        transactions,
        base_currency: EUR,
        market: &market,
        instruments: &instruments,
        benchmark: None,
        targets: None,
        from: date(from),
        to: date(to),
    })
    .expect("a valid book")
}

fn within(actual: Option<Decimal>, expected: &str) -> bool {
    actual.is_some_and(|actual| (actual - dec(expected)).abs() <= dec("0.01"))
}

#[test]
fn a_buy_without_a_deposit_adds_its_market_value() {
    let report = report(&[broker(false)], &[first_buy()], "2026-01-05", "2026-01-06");

    let values: Vec<Decimal> = report.points.iter().map(|point| point.value).collect();
    assert_eq!(values, [dec("1000"), dec("1100")]);
    assert_eq!(report.points[0].flow, dec("1005"), "the cost with its fee");
    assert_eq!(report.cash_value, Some(Decimal::ZERO));
    assert!(within(report.twr_percent, "10"), "{:?}", report.twr_percent);
}

#[test]
fn a_tracked_account_still_counts_the_cash_the_buy_spent() {
    let report = report(&[broker(true)], &[first_buy()], "2026-01-05", "2026-01-06");

    let values: Vec<Decimal> = report.points.iter().map(|point| point.value).collect();
    assert_eq!(values, [dec("-5"), dec("95")]);
    assert_eq!(report.points[0].flow, Decimal::ZERO);
    assert_eq!(report.cash_value, Some(dec("-1005")));
}

#[test]
fn a_dividend_is_paid_out_as_return() {
    let dividend = Transaction {
        instrument_id: Some(STOCK),
        ..money(2, Kind::Dividend, "2026-01-07", "20")
    };
    let transactions = [first_buy(), dividend];

    let report = report(&[broker(false)], &transactions, "2026-01-05", "2026-01-07");

    assert_eq!(
        report.points[2].value,
        dec("1100"),
        "the dividend is not held"
    );
    assert_eq!(report.points[2].flow, dec("-20"));
    // 1.10 * (1100 + 20) / 1100 = 1.12
    assert!(within(report.twr_percent, "12"), "{:?}", report.twr_percent);
}

#[test]
fn interest_is_paid_out_as_return() {
    let transactions = [first_buy(), money(2, Kind::Interest, "2026-01-07", "20")];

    let report = report(&[broker(false)], &transactions, "2026-01-05", "2026-01-07");

    assert_eq!(report.points[2].flow, dec("-20"));
    assert!(within(report.twr_percent, "12"), "{:?}", report.twr_percent);
}

#[test]
fn a_standalone_fee_lowers_the_return() {
    let transactions = [first_buy(), money(2, Kind::Fee, "2026-01-07", "22")];

    let report = report(&[broker(false)], &transactions, "2026-01-05", "2026-01-07");

    assert_eq!(report.points[2].flow, dec("22"));
    // 1.10 * (1100 - 22) / 1100 = 1.078
    assert!(
        within(report.twr_percent, "7.8"),
        "{:?}",
        report.twr_percent
    );
}

#[test]
fn a_deposit_and_a_withdrawal_change_nothing() {
    let transactions = [
        first_buy(),
        money(2, Kind::Deposit, "2026-01-06", "5000"),
        money(3, Kind::Withdrawal, "2026-01-07", "300"),
    ];

    let report = report(&[broker(false)], &transactions, "2026-01-05", "2026-01-07");

    let values: Vec<Decimal> = report.points.iter().map(|point| point.value).collect();
    let flows: Vec<Decimal> = report.points.iter().map(|point| point.flow).collect();
    assert_eq!(values, [dec("1000"), dec("1100"), dec("1100")]);
    assert_eq!(flows, [dec("1005"), Decimal::ZERO, Decimal::ZERO]);
    assert_eq!(report.cash_value, Some(Decimal::ZERO));
    assert!(within(report.twr_percent, "10"), "{:?}", report.twr_percent);
}

#[test]
fn a_sale_takes_its_proceeds_out_of_the_value() {
    let transactions = [
        first_buy(),
        trade(2, Kind::Sell, "2026-01-07", "5", "110", "0"),
    ];

    let report = report(&[broker(false)], &transactions, "2026-01-05", "2026-01-07");

    assert_eq!(report.points[2].value, dec("550"));
    assert_eq!(report.points[2].flow, dec("-550"));
    assert!(within(report.twr_percent, "10"), "{:?}", report.twr_percent);
}

#[test]
fn a_buy_inside_the_range_gives_a_money_weighted_return() {
    // Nothing is held on 2026-01-04; 1,005 goes in a day later, and the
    // holding is worth 1,210 at the range's end, 364 days after the buy:
    // (1210 / 1005) ^ (365 / 364) - 1 = 20.46%.
    let report = report(&[broker(false)], &[first_buy()], "2026-01-04", "2027-01-04");

    let xirr = report
        .xirr_percent
        .expect("a buy and an end value give an XIRR");
    assert!((xirr - dec("20.46")).abs() <= dec("0.01"), "{xirr}");
}

#[test]
fn a_foreign_buy_is_money_in_at_the_rate_the_book_applied() {
    let buy = Transaction {
        instrument_id: Some(US_STOCK),
        currency: USD.to_owned(),
        fx_rate: Some(dec("0.9")),
        ..trade(1, Kind::Buy, "2026-01-05", "10", "100", "0")
    };

    let report = report(&[broker(false)], &[buy], "2026-01-05", "2026-01-05");

    assert_eq!(
        report.points[0].flow,
        dec("900"),
        "1,000 USD at 0.9 EUR each"
    );
    // The value takes the ECB rate: 1,000 USD at 1.25 USD per euro.
    assert_eq!(report.points[0].value, dec("800"));
}

#[test]
fn a_savings_account_counts_its_cash_without_the_setting() {
    let savings = Account {
        id: SAVINGS,
        kind: AccountKind::Savings,
        currency: EUR.to_owned(),
        tracks_cash: false,
    };
    let transactions = [
        first_buy(),
        Transaction {
            account_id: SAVINGS,
            ..money(2, Kind::Deposit, "2026-01-05", "300")
        },
    ];

    let report = report(
        &[broker(false), savings],
        &transactions,
        "2026-01-05",
        "2026-01-05",
    );

    assert_eq!(report.points[0].value, dec("1300"));
    assert_eq!(
        report.points[0].flow,
        dec("1305"),
        "the buy and the deposit"
    );
    assert_eq!(report.cash_value, Some(dec("300")));
}

#[test]
fn uncounted_cash_without_a_rate_leaves_the_end_valuation_whole() {
    // The account keeps SEK, which has no ECB rate in the fixture; its cash is
    // overdrawn by the buy but not counted, so the end valuation misses nothing.
    let account = Account {
        currency: "SEK".to_owned(),
        ..broker(false)
    };
    let buy = Transaction {
        fx_rate: Some(dec("11")),
        ..first_buy()
    };

    let report = report(&[account], &[buy], "2026-01-05", "2026-01-05");

    assert!(
        report.unpriced_currencies_at_end.is_empty(),
        "{:?}",
        report.unpriced_currencies_at_end
    );
    assert_eq!(report.holdings[0].value, dec("1000"));
}

#[test]
fn uncounted_cash_has_no_allocation_bucket() {
    let report = report(&[broker(false)], &[first_buy()], "2026-01-05", "2026-01-05");

    let classes: Vec<(&str, Decimal)> = report
        .allocation
        .asset_class
        .iter()
        .map(|share| (share.key.as_str(), share.weight_percent))
        .collect();
    assert_eq!(classes, [("equity", dec("100"))]);
    assert_eq!(report.holdings[0].weight_percent, dec("100"));
}
