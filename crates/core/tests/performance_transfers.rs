//! Unpaired transfers as external flows in a range's performance.
//!
//! A transfer that crosses the book's edge is external money: TWR and XIRR
//! must not read it as a return. A paired transfer stays inside the book and
//! is no flow at all. The expected figures follow the same rules as
//! `performance.rs` (a flow lands at its day's close, XIRR is act/365).

use std::collections::BTreeMap;
use std::str::FromStr;

use jiff::civil::Date;
use rust_decimal::Decimal;
use saffron_core::{
    book::{Account, AccountKind, Kind, Transaction},
    performance::{Close, Input, InstrumentInfo, Market, Report, read},
};

const EUR: &str = "EUR";
const STOCK: i64 = 1;

fn dec(text: &str) -> Decimal {
    Decimal::from_str(text).expect("a decimal fixture")
}

fn date(text: &str) -> Date {
    text.parse().expect("a date fixture")
}

fn account(id: i64, currency: &str) -> Account {
    Account {
        id,
        kind: AccountKind::BookEntry,
        currency: currency.to_owned(),
        tracks_cash: true,
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "the fixture mirrors the fields of a transaction"
)]
fn transaction(
    id: i64,
    account_id: i64,
    instrument_id: Option<i64>,
    kind: Kind,
    day: &str,
    quantity: Option<&str>,
    price: Option<&str>,
    amount: Option<&str>,
) -> Transaction {
    Transaction {
        id,
        account_id,
        instrument_id,
        kind,
        date: date(day),
        quantity: quantity.map(dec),
        price: price.map(dec),
        amount: amount.map(dec),
        fee: Decimal::ZERO,
        currency: EUR.to_owned(),
        fx_rate: None,
    }
}

fn deposit(id: i64, account_id: i64, day: &str, amount: &str) -> Transaction {
    transaction(
        id,
        account_id,
        None,
        Kind::Deposit,
        day,
        None,
        None,
        Some(amount),
    )
}

fn buy(
    id: i64,
    account_id: i64,
    instrument: i64,
    day: &str,
    quantity: &str,
    price: &str,
) -> Transaction {
    transaction(
        id,
        account_id,
        Some(instrument),
        Kind::Buy,
        day,
        Some(quantity),
        Some(price),
        None,
    )
}

fn transfer_in(
    id: i64,
    account_id: i64,
    instrument: i64,
    day: &str,
    quantity: &str,
    price: &str,
) -> Transaction {
    transaction(
        id,
        account_id,
        Some(instrument),
        Kind::TransferIn,
        day,
        Some(quantity),
        Some(price),
        None,
    )
}

fn transfer_out(
    id: i64,
    account_id: i64,
    instrument: i64,
    day: &str,
    quantity: &str,
    price: Option<&str>,
) -> Transaction {
    transaction(
        id,
        account_id,
        Some(instrument),
        Kind::TransferOut,
        day,
        Some(quantity),
        price,
        None,
    )
}

fn closes(entries: &[(&str, &str)]) -> Vec<Close> {
    entries
        .iter()
        .map(|(day, value)| Close {
            date: date(day),
            value: dec(value),
        })
        .collect()
}

fn market(prices: &[(i64, &[(&str, &str)])]) -> Market {
    let mut market = Market::default();
    for (instrument, entries) in prices {
        market.prices.insert(*instrument, closes(entries));
    }
    market.currencies.insert(STOCK, EUR.to_owned());
    market
}

fn report(
    accounts: &[Account],
    transactions: &[Transaction],
    market: &Market,
    from: &str,
    to: &str,
) -> Report {
    let instruments: BTreeMap<i64, InstrumentInfo> = BTreeMap::new();
    read(&Input {
        accounts,
        transactions,
        base_currency: EUR,
        market,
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
fn an_unpaired_transfer_in_is_not_a_return() {
    // The audit probe: 10 units moved in at a flat price of 50 read as a 50%
    // TWR and a 4,346.66% XIRR before the transfer counted as an external flow.
    let accounts = [account(1, EUR)];
    let transactions = [
        deposit(1, 1, "2026-01-02", "1000"),
        buy(2, 1, STOCK, "2026-01-05", "10", "50"),
        transfer_in(3, 1, STOCK, "2026-01-10", "10", "50"),
    ];
    let market = market(&[(STOCK, &[("2026-01-05", "50")])]);

    let report = report(
        &accounts,
        &transactions,
        &market,
        "2026-01-02",
        "2026-02-10",
    );

    let arrival = &report.points[8];
    assert_eq!(arrival.flow, dec("500"), "the arriving transfer");
    assert_eq!(arrival.value, dec("1500"), "the day it arrives");
    assert!(
        within(report.twr_percent, "0"),
        "TWR {:?}",
        report.twr_percent
    );
    assert!(
        within(report.xirr_percent, "0"),
        "XIRR {:?}",
        report.xirr_percent
    );
}

#[test]
fn an_unpaired_transfer_in_flows_at_its_stated_price() {
    let accounts = [account(1, EUR)];
    let transactions = [
        deposit(1, 1, "2026-01-02", "1000"),
        transfer_in(2, 1, STOCK, "2026-01-10", "10", "40"),
    ];
    let market = market(&[(STOCK, &[("2026-01-05", "50")])]);

    let report = report(
        &accounts,
        &transactions,
        &market,
        "2026-01-02",
        "2026-02-10",
    );

    let arrival = &report.points[8];
    assert_eq!(arrival.flow, dec("400"), "the price the row states");
    assert_eq!(arrival.value, dec("1500"), "the units at the day's close");
    // The 10-per-unit gap between the stated price and the close is the day's
    // return: the flow is the price the row states, not the market value.
    assert!(
        within(report.twr_percent, "10"),
        "TWR {:?}",
        report.twr_percent
    );
    assert!(
        within(report.xirr_percent, "98.5108"),
        "XIRR {:?}",
        report.xirr_percent
    );
}

#[test]
fn an_unpaired_transfer_out_is_not_a_loss() {
    let accounts = [account(1, EUR)];
    let transactions = [
        deposit(1, 1, "2026-01-02", "1000"),
        buy(2, 1, STOCK, "2026-01-05", "20", "50"),
        transfer_out(3, 1, STOCK, "2026-01-10", "10", None),
    ];
    let market = market(&[(STOCK, &[("2026-01-05", "50")])]);

    let report = report(
        &accounts,
        &transactions,
        &market,
        "2026-01-02",
        "2026-02-10",
    );

    let departure = &report.points[8];
    assert_eq!(departure.flow, dec("-500"), "the leaving transfer");
    assert_eq!(departure.value, dec("500"), "the day it leaves");
    assert!(
        within(report.twr_percent, "0"),
        "TWR {:?}",
        report.twr_percent
    );
    assert!(
        within(report.xirr_percent, "0"),
        "XIRR {:?}",
        report.xirr_percent
    );
}

#[test]
fn a_paired_transfer_is_not_a_flow() {
    let accounts = [account(1, EUR), account(2, EUR)];
    let transactions = [
        deposit(1, 1, "2026-01-02", "1000"),
        buy(2, 1, STOCK, "2026-01-05", "10", "50"),
        transfer_out(3, 1, STOCK, "2026-01-10", "10", None),
        transfer_in(4, 2, STOCK, "2026-01-10", "10", "50"),
    ];
    let market = market(&[(STOCK, &[("2026-01-05", "50")])]);

    let report = report(
        &accounts,
        &transactions,
        &market,
        "2026-01-02",
        "2026-02-10",
    );

    let moved = &report.points[8];
    assert_eq!(moved.flow, dec("0"), "the move stays inside the book");
    assert_eq!(moved.value, dec("1000"), "the day it moves");
    assert!(
        within(report.twr_percent, "0"),
        "TWR {:?}",
        report.twr_percent
    );
    assert!(
        within(report.xirr_percent, "0"),
        "XIRR {:?}",
        report.xirr_percent
    );
}

#[test]
fn a_transfer_out_is_valued_at_the_close_not_a_stated_price() {
    // The API and the importer can store a price on a transfer out; the engine
    // ignores it, so the flow follows the day's close and the move is no return.
    let accounts = [account(1, EUR)];
    let transactions = [
        deposit(1, 1, "2026-01-02", "1000"),
        buy(2, 1, STOCK, "2026-01-05", "20", "50"),
        transfer_out(3, 1, STOCK, "2026-01-10", "10", Some("40")),
    ];
    let market = market(&[(STOCK, &[("2026-01-05", "50")])]);

    let report = report(
        &accounts,
        &transactions,
        &market,
        "2026-01-02",
        "2026-02-10",
    );

    let departure = &report.points[8];
    assert_eq!(departure.flow, dec("-500"), "the close, not the row's 40");
    assert!(
        within(report.twr_percent, "0"),
        "TWR {:?}",
        report.twr_percent
    );
}

#[test]
fn a_transfer_on_another_day_is_its_own_flow() {
    let accounts = [account(1, EUR)];
    let transactions = [
        deposit(1, 1, "2026-01-02", "1000"),
        buy(2, 1, STOCK, "2026-01-05", "20", "50"),
        transfer_out(3, 1, STOCK, "2026-01-08", "10", None),
        transfer_in(4, 1, STOCK, "2026-01-09", "10", "50"),
    ];
    let market = market(&[(STOCK, &[("2026-01-05", "50")])]);

    let report = report(
        &accounts,
        &transactions,
        &market,
        "2026-01-02",
        "2026-02-10",
    );

    assert_eq!(report.points[6].flow, dec("-500"), "the day it leaves");
    assert_eq!(report.points[7].flow, dec("500"), "the day it arrives");
    assert!(
        within(report.twr_percent, "0"),
        "TWR {:?}",
        report.twr_percent
    );
    assert!(
        within(report.xirr_percent, "0"),
        "XIRR {:?}",
        report.xirr_percent
    );
}

#[test]
fn transfers_of_different_quantities_are_not_paired() {
    let accounts = [account(1, EUR)];
    let transactions = [
        deposit(1, 1, "2026-01-02", "1000"),
        buy(2, 1, STOCK, "2026-01-05", "20", "50"),
        transfer_out(3, 1, STOCK, "2026-01-10", "10", None),
        transfer_in(4, 1, STOCK, "2026-01-10", "8", "50"),
    ];
    let market = market(&[(STOCK, &[("2026-01-05", "50")])]);

    let report = report(
        &accounts,
        &transactions,
        &market,
        "2026-01-02",
        "2026-02-10",
    );

    let moved = &report.points[8];
    assert_eq!(moved.flow, dec("-100"), "10 leave and 8 arrive");
    assert_eq!(moved.value, dec("900"));
    assert!(
        within(report.twr_percent, "0"),
        "TWR {:?}",
        report.twr_percent
    );
    assert!(
        within(report.xirr_percent, "0"),
        "XIRR {:?}",
        report.xirr_percent
    );
}
