//! The live provider endpoints. These call the internet, so they only run on
//! request: `just live`.

use jiff::{Timestamp, ToSpan, tz::TimeZone};
use saffron_core::instrument::{InstrumentKind, Isin};
use saffron_market::{ecb::Ecb, ft::Ft, op::Op, yahoo::Yahoo};

#[tokio::test]
#[ignore = "calls FT markets; run with `just live`"]
async fn ft_finds_the_op_fund_and_serves_its_recent_navs() {
    let ft = Ft::live().expect("client");
    let isin = Isin::parse("FI4000315700").expect("isin");
    let today = Timestamp::now().to_zoned_datetime(TimeZone::UTC).date();

    let fund = ft.find_fund(&isin).await.expect("search");
    let navs = ft
        .history(&fund, today - 30.days(), today)
        .await
        .expect("history");

    assert_eq!(
        (fund.symbol.as_str(), fund.currency.as_str()),
        ("FI4000315700:EUR", "EUR")
    );
    // A month holds about twenty trading days; ten leaves room for holidays.
    assert!(navs.len() >= 10, "a month of daily NAVs: {navs:?}");
}

#[tokio::test]
#[ignore = "calls OP; run with `just live`"]
async fn op_lists_its_funds_with_recent_navs() {
    let op = Op::live().expect("client");
    let today = Timestamp::now().to_zoned_datetime(TimeZone::UTC).date();

    let funds = op.funds().await.expect("fund list");

    let recent = funds
        .iter()
        .filter(|fund| fund.date >= today - 14.days())
        .count();
    assert!(
        recent > 10,
        "{recent} of {} funds have a NAV from the last two weeks",
        funds.len()
    );
}

#[tokio::test]
#[ignore = "calls Yahoo Finance; run with `just live`"]
async fn the_op_fund_isin_resolves_on_yahoo() {
    let yahoo = Yahoo::live().expect("client");

    let hits = yahoo.search("FI4000315700").await.expect("search");
    let listing = yahoo.details("0P0001DHRJ.F").await.expect("details");

    assert!(
        hits.iter().any(|hit| hit.symbol == "0P0001DHRJ.F"),
        "{hits:?}"
    );
    assert_eq!(
        (
            listing.name.as_str(),
            listing.currency.as_str(),
            listing.kind
        ),
        ("OP-Suomi Indeksi B", "EUR", InstrumentKind::Fund)
    );
}

#[tokio::test]
#[ignore = "calls the ECB; run with `just live`"]
async fn the_ecb_serves_rates_and_history() {
    let ecb = Ecb::live().expect("client");

    let day = ecb.daily().await.expect("daily rates");
    let history = ecb.history().await.expect("history");

    assert!(!day.per_eur.is_empty(), "a currency on the newest day");
    assert!(
        history.len() > 1000,
        "the archive holds years of days ({})",
        history.len()
    );
}

#[tokio::test]
#[ignore = "calls Yahoo Finance; run with `just live`"]
async fn the_op_fund_answers_with_a_quote_and_history() {
    let yahoo = Yahoo::live().expect("client");

    let spots = yahoo.quotes(&["0P0001DHRJ.F", "NOKIA.HE"]).await;
    let history = yahoo
        .history(
            "NOKIA.HE",
            jiff::civil::date(2026, 11, 1),
            jiff::civil::date(2026, 11, 26),
        )
        .await;

    assert!(
        spots.as_ref().is_ok_and(|spots| !spots.is_empty()),
        "a batched quote: {spots:?}"
    );
    assert!(
        history
            .as_ref()
            .is_ok_and(|history| !history.closes.is_empty()),
        "a month of daily closes: {history:?}"
    );
}
