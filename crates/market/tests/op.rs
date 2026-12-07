//! The OP fund client against the local stand-in: one page read and one list
//! read, reduced to name, ISIN, NAV, NAV date, and investment region.

use std::str::FromStr;

use jiff::civil::date;
use rust_decimal::Decimal;
use saffron_market::{MarketError, mock::MockMarket};

#[tokio::test]
async fn one_page_and_one_list_answer_the_funds() {
    let market = MockMarket::start().await;
    let op = market.op_client().expect("an OP client");

    let funds = op.funds().await.expect("the funds");

    assert_eq!(funds.len(), 2);
    assert_eq!(funds[0].name, "OP-Amerikka");
    assert_eq!(funds[0].isin, "FI4000088042");
    assert_eq!(
        funds[0].price,
        Decimal::from_str("319.96").expect("decimal")
    );
    assert_eq!(funds[0].date, date(2026, 12, 3));
    assert_eq!(funds[0].region.as_deref(), Some("NORTH-AMERICA"));
    assert_eq!(funds[1].name, "OP-Metsänomistaja");
    assert_eq!(funds[1].isin, "FI4000108436");
    assert_eq!(funds[1].date, date(2026, 9, 30));
    assert_eq!(funds[1].region.as_deref(), Some("NORDIC"));
    assert_eq!(market.requests(), 2, "one page and one list");
}

#[tokio::test]
async fn a_challenge_page_is_a_bad_response() {
    let market = MockMarket::start().await;
    market.serve_challenge_page();
    let op = market.op_client().expect("an OP client");

    assert!(matches!(op.funds().await, Err(MarketError::BadResponse(_))));
}
