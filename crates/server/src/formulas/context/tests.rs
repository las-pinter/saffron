//! Context tests over the API views.

use std::collections::{BTreeMap, BTreeSet};

use rust_decimal::Decimal;
use saffron_core::formula::{Context, EvalError, Formula, Scope, Value};

use crate::performance::{AllocationView, PerformanceView, ShareView};
use crate::positions::{PositionView, PositionsView};
use crate::prices::PriceView;

use super::{Classification, HoldingValues, Marks, PortfolioValues};

fn price(close: &str) -> PriceView {
    PriceView {
        date: "2026-12-04".to_owned(),
        close: close.to_owned(),
        currency: "GBP".to_owned(),
        source: "manual".to_owned(),
        as_of: "2026-12-04T18:00:00Z".to_owned(),
        checked_at: "2026-12-04T18:00:00Z".to_owned(),
        stale: false,
    }
}

fn position(
    account_id: i64,
    instrument_id: i64,
    value: &str,
    weight: &str,
    quantity: &str,
) -> PositionView {
    PositionView {
        account_id,
        instrument_id,
        instrument_name: format!("Instrument {instrument_id}"),
        instrument_currency: "GBP".to_owned(),
        quantity: quantity.to_owned(),
        value: value.to_owned(),
        weight_percent: weight.to_owned(),
        day_change_value: Some("1".to_owned()),
        day_change_percent: Some("0.5".to_owned()),
        cost_basis: "100".to_owned(),
        average_cost: Some("10".to_owned()),
        unrealised: Some("20".to_owned()),
        account_currency: "USD".to_owned(),
        average_cost_instrument: Some("9".to_owned()),
        latest_price: Some(price("11")),
    }
}

fn share(key: &str, value: &str, weight: &str, drift: Option<&str>) -> ShareView {
    ShareView {
        key: key.to_owned(),
        value: value.to_owned(),
        weight_percent: weight.to_owned(),
        target_percent: None,
        drift_pp: drift.map(ToOwned::to_owned),
    }
}

fn positions() -> PositionsView {
    PositionsView {
        base_currency: "EUR".to_owned(),
        as_of: "2026-12-04".to_owned(),
        total: "1000".to_owned(),
        cash_value: Some("250".to_owned()),
        day_change_value: Some("10".to_owned()),
        day_change_percent: Some("1".to_owned()),
        positions: vec![
            position(1, 1, "300", "30", "10"),
            position(2, 2, "200", "20", "5"),
            position(3, 2, "100", "10", "5"),
        ],
        unpriced_instruments: Vec::new(),
        unpriced_currencies: Vec::new(),
    }
}

fn performance() -> PerformanceView {
    PerformanceView {
        from: "2025-12-04".to_owned(),
        to: "2026-12-04".to_owned(),
        base_currency: "EUR".to_owned(),
        points: Vec::new(),
        twr_percent: Some("5".to_owned()),
        xirr_percent: Some("4".to_owned()),
        day_change_value: None,
        day_change_percent: None,
        benchmark_percent: Some("3".to_owned()),
        benchmark: None,
        allocation: AllocationView {
            asset_class: vec![
                share("equity", "500", "50", Some("5")),
                share("bond", "250", "25", None),
                share("cash", "250", "25", None),
            ],
            region: vec![share("europe", "250", "25", Some("2"))],
        },
        unpriced_instruments: Vec::new(),
        unpriced_currencies: Vec::new(),
    }
}

fn portfolio() -> PortfolioValues {
    PortfolioValues::new(
        &positions(),
        &performance(),
        Some(Decimal::from(250)),
        Decimal::from(2),
    )
}

fn evaluate(scope: Scope, expression: &str, context: &dyn Context) -> Result<Value, EvalError> {
    Formula::parse(scope, expression)
        .unwrap_or_else(|error| panic!("{expression}: {error}"))
        .evaluate(context)
}

fn value(scope: Scope, expression: &str, context: &dyn Context) -> Value {
    evaluate(scope, expression, context).unwrap_or_else(|error| panic!("{expression}: {error}"))
}

#[test]
fn portfolio_fields_match_the_views() {
    let context = portfolio();
    for (expression, expected) in [
        ("portfolio.total_value", Decimal::from(1000)),
        ("portfolio.cash_value", Decimal::from(250)),
        ("portfolio.invested_value", Decimal::from(750)),
        ("portfolio.day_change_value", Decimal::from(10)),
        ("portfolio.day_change_percent", Decimal::from(1)),
        ("portfolio.holdings_count", Decimal::from(2)),
        ("portfolio.twr_percent", Decimal::from(5)),
        ("portfolio.xirr_percent", Decimal::from(4)),
        ("portfolio.benchmark_percent", Decimal::from(3)),
        ("portfolio.benchmark_gap_pp", Decimal::from(2)),
    ] {
        assert_eq!(
            value(Scope::Portfolio, expression, &context),
            Value::Number(expected),
            "{expression}"
        );
    }
    assert_eq!(
        value(Scope::Portfolio, "portfolio.base_currency", &context),
        Value::Text("EUR".to_owned())
    );
}

#[test]
fn a_missing_performance_value_is_unavailable() {
    let mut view = performance();
    view.twr_percent = None;
    view.benchmark_percent = None;
    let context = PortfolioValues::new(
        &positions(),
        &view,
        Some(Decimal::from(250)),
        Decimal::from(2),
    );

    for (expression, name) in [
        ("portfolio.twr_percent", "portfolio.twr_percent"),
        ("portfolio.benchmark_gap_pp", "portfolio.benchmark_gap_pp"),
    ] {
        assert_eq!(
            evaluate(Scope::Portfolio, expression, &context).expect_err(expression),
            EvalError::Unavailable {
                name: name.to_owned()
            },
            "{expression}"
        );
    }
}

#[test]
fn allocation_functions_read_the_shares() {
    let context = portfolio();
    for (expression, expected) in [
        (
            "portfolio.asset_class_weight(\"equity\")",
            Decimal::from(50),
        ),
        ("portfolio.asset_class_weight(\"gold\")", Decimal::ZERO),
        ("portfolio.asset_class_drift(\"equity\")", Decimal::from(5)),
        ("portfolio.region_weight(\"europe\")", Decimal::from(25)),
        ("portfolio.region_weight(\"asia\")", Decimal::ZERO),
        ("portfolio.region_drift(\"europe\")", Decimal::from(2)),
    ] {
        assert_eq!(
            value(Scope::Portfolio, expression, &context),
            Value::Number(expected),
            "{expression}"
        );
    }
    for expression in [
        "portfolio.asset_class_drift(\"gold\")",
        "portfolio.asset_class_drift(\"bond\")",
        "portfolio.region_drift(\"asia\")",
    ] {
        assert!(
            matches!(
                evaluate(Scope::Portfolio, expression, &context),
                Err(EvalError::Unavailable { .. })
            ),
            "{expression}"
        );
    }
}

#[test]
fn weights_sum_across_accounts() {
    let context = portfolio();
    for (expression, expected) in [
        ("portfolio.max_weight()", Decimal::from(30)),
        ("portfolio.top_weight(1)", Decimal::from(30)),
        ("portfolio.top_weight(2)", Decimal::from(60)),
        ("portfolio.top_weight(0)", Decimal::ZERO),
        ("portfolio.top_weight(99)", Decimal::from(60)),
        ("portfolio.top_weight(10000000000)", Decimal::from(60)),
    ] {
        assert_eq!(
            value(Scope::Portfolio, expression, &context),
            Value::Number(expected),
            "{expression}"
        );
    }
}

#[test]
fn cash_comes_from_the_book_not_the_allocation_bucket() {
    let mut view = performance();
    let cash = view
        .allocation
        .asset_class
        .iter_mut()
        .find(|share| share.key == "cash")
        .expect("the fixture has cash");
    cash.value = "999".to_owned();
    let context = PortfolioValues::new(
        &positions(),
        &view,
        Some(Decimal::from(250)),
        Decimal::from(2),
    );

    assert_eq!(
        value(Scope::Portfolio, "portfolio.cash_value", &context),
        Value::Number(Decimal::from(250))
    );
}

#[test]
fn a_price_gap_makes_the_money_fields_unavailable() {
    let mut positions = positions();
    positions.unpriced_instruments.push(3);
    let mut view = performance();
    view.unpriced_instruments.push(3);
    let context = PortfolioValues::new(
        &positions,
        &view,
        Some(Decimal::from(250)),
        Decimal::from(3),
    );

    for expression in [
        "portfolio.total_value",
        "portfolio.invested_value",
        "portfolio.day_change_value",
        "portfolio.max_weight()",
        "portfolio.asset_class_weight(\"equity\")",
    ] {
        assert!(
            matches!(
                evaluate(Scope::Portfolio, expression, &context),
                Err(EvalError::Unavailable { .. })
            ),
            "{expression}"
        );
    }
    // Cash does not depend on a holding's price, and the count still includes
    // the holding the report could not value.
    assert_eq!(
        value(Scope::Portfolio, "portfolio.cash_value", &context),
        Value::Number(Decimal::from(250))
    );
    assert_eq!(
        value(Scope::Portfolio, "portfolio.holdings_count", &context),
        Value::Number(Decimal::from(3))
    );
}

#[test]
fn a_rate_gap_hides_the_total_but_not_the_cash() {
    let mut positions = positions();
    positions.unpriced_currencies.push("USD".to_owned());
    let context = PortfolioValues::new(
        &positions,
        &performance(),
        Some(Decimal::from(250)),
        Decimal::from(2),
    );

    for expression in ["portfolio.total_value", "portfolio.invested_value"] {
        assert!(
            matches!(
                evaluate(Scope::Portfolio, expression, &context),
                Err(EvalError::Unavailable { .. })
            ),
            "{expression}"
        );
    }
    assert_eq!(
        value(Scope::Portfolio, "portfolio.cash_value", &context),
        Value::Number(Decimal::from(250))
    );
}

#[test]
fn a_missing_cash_rate_makes_cash_unavailable() {
    let context = PortfolioValues::new(&positions(), &performance(), None, Decimal::from(2));

    for expression in ["portfolio.cash_value", "portfolio.invested_value"] {
        assert!(
            matches!(
                evaluate(Scope::Portfolio, expression, &context),
                Err(EvalError::Unavailable { .. })
            ),
            "{expression}"
        );
    }
}

#[test]
fn a_performance_gap_makes_the_returns_unavailable() {
    let mut view = performance();
    view.unpriced_instruments.push(9);
    let context = PortfolioValues::new(
        &positions(),
        &view,
        Some(Decimal::from(250)),
        Decimal::from(2),
    );

    for expression in ["portfolio.twr_percent", "portfolio.benchmark_gap_pp"] {
        assert!(
            matches!(
                evaluate(Scope::Portfolio, expression, &context),
                Err(EvalError::Unavailable { .. })
            ),
            "{expression}"
        );
    }
}

#[test]
fn a_portfolio_gap_does_not_hide_the_benchmark() {
    let mut view = performance();
    view.unpriced_instruments.push(9);
    let context = PortfolioValues::new(
        &positions(),
        &view,
        Some(Decimal::from(250)),
        Decimal::from(2),
    );

    assert_eq!(
        value(Scope::Portfolio, "portfolio.benchmark_percent", &context),
        Value::Number(Decimal::from(3))
    );
}

#[test]
fn an_unpriced_holding_has_only_the_book_fields() {
    let holding = crate::book::holdings::HoldingView {
        instrument_id: 1,
        quantity: "10".to_owned(),
        cost_basis: "100".to_owned(),
        average_cost: Some("10".to_owned()),
        lots: Vec::new(),
    };
    let context = HoldingValues::unpriced(
        &holding,
        "USD",
        "GBP",
        Classification {
            kind: "stock",
            asset_class: "equity",
            region: "europe",
        },
        None,
        Some(&Marks::default()),
    );

    assert_eq!(
        value(Scope::Holding, "holding.quantity", &context),
        Value::Number(Decimal::from(10))
    );
    assert_eq!(
        value(Scope::Holding, "holding.cost_basis_account", &context),
        Value::Number(Decimal::from(100))
    );
    for expression in [
        "holding.value_base",
        "holding.latest_price",
        "holding.unrealised_percent",
    ] {
        assert!(
            matches!(
                evaluate(Scope::Holding, expression, &context),
                Err(EvalError::Unavailable { .. })
            ),
            "{expression}"
        );
    }
}

#[test]
fn a_holding_weight_is_unavailable_when_the_total_is_partial() {
    let mut view = positions();
    view.unpriced_instruments.push(9);
    let context = HoldingValues::new(
        &view,
        &position(1, 1, "300", "30", "10"),
        Classification {
            kind: "stock",
            asset_class: "equity",
            region: "europe",
        },
        Some(&Marks::default()),
    );

    assert_eq!(
        value(Scope::Holding, "holding.value_base", &context),
        Value::Number(Decimal::from(300))
    );
    assert!(matches!(
        evaluate(Scope::Holding, "holding.weight_percent", &context),
        Err(EvalError::Unavailable { .. })
    ));
}

fn holding() -> HoldingValues {
    HoldingValues::new(
        &positions(),
        &position(1, 1, "300", "30", "10"),
        Classification {
            kind: "stock",
            asset_class: "equity",
            region: "europe",
        },
        Some(&Marks::default()),
    )
}

#[test]
fn holding_fields_match_the_position() {
    let context = holding();
    for (expression, expected) in [
        ("holding.value_base", Decimal::from(300)),
        ("holding.weight_percent", Decimal::from(30)),
        ("holding.day_change_value_base", Decimal::from(1)),
        ("holding.day_change_percent", Decimal::new(5, 1)),
        ("holding.quantity", Decimal::from(10)),
        ("holding.unrealised_percent", Decimal::from(20)),
        ("holding.cost_basis_account", Decimal::from(100)),
        ("holding.average_cost_account", Decimal::from(10)),
        ("holding.unrealised_account", Decimal::from(20)),
        ("holding.average_cost_instrument", Decimal::from(9)),
        ("holding.latest_price", Decimal::from(11)),
    ] {
        assert_eq!(
            value(Scope::Holding, expression, &context),
            Value::Number(expected),
            "{expression}"
        );
    }
    for (expression, expected) in [
        ("holding.account_currency", "USD"),
        ("holding.instrument_currency", "GBP"),
        ("holding.instrument_kind", "stock"),
        ("holding.asset_class", "equity"),
        ("holding.region", "europe"),
    ] {
        assert_eq!(
            value(Scope::Holding, expression, &context),
            Value::Text(expected.to_owned()),
            "{expression}"
        );
    }
}

#[test]
fn a_holding_without_a_cost_basis_has_no_unrealised_percent() {
    let mut position = position(1, 1, "300", "30", "10");
    position.cost_basis = "0".to_owned();
    let context = HoldingValues::new(
        &positions(),
        &position,
        Classification {
            kind: "stock",
            asset_class: "equity",
            region: "europe",
        },
        Some(&Marks::default()),
    );

    assert_eq!(
        evaluate(Scope::Holding, "holding.unrealised_percent", &context)
            .expect_err("there is no cost basis to divide by"),
        EvalError::Unavailable {
            name: "holding.unrealised_percent".to_owned()
        }
    );
}

#[test]
fn a_missing_price_is_unavailable() {
    let mut position = position(1, 1, "300", "30", "10");
    position.latest_price = None;
    position.day_change_value = None;
    position.day_change_percent = None;
    let context = HoldingValues::new(
        &positions(),
        &position,
        Classification {
            kind: "stock",
            asset_class: "equity",
            region: "europe",
        },
        Some(&Marks::default()),
    );

    for expression in [
        "holding.latest_price",
        "holding.day_change_value_base",
        "holding.day_change_percent",
    ] {
        assert!(
            matches!(
                evaluate(Scope::Holding, expression, &context),
                Err(EvalError::Unavailable { .. })
            ),
            "{expression}"
        );
    }
}

#[test]
fn a_holding_reads_its_peak_fall_and_a_broken_reason() {
    let marks = Marks {
        fall: BTreeMap::from([(1, Decimal::from(25))]),
        broken: BTreeSet::from([1]),
    };
    let context = HoldingValues::new(
        &positions(),
        &position(1, 1, "300", "30", "10"),
        Classification {
            kind: "stock",
            asset_class: "equity",
            region: "europe",
        },
        Some(&marks),
    );

    assert_eq!(
        value(Scope::Holding, "holding.fall_from_peak_percent", &context),
        Value::Number(Decimal::from(25))
    );
    assert_eq!(
        value(Scope::Holding, "holding.reason_broken", &context),
        Value::Boolean(true)
    );
}

#[test]
fn a_holding_with_no_fall_and_a_whole_reason_reads_zero_levels() {
    let context = holding();

    assert!(
        matches!(
            evaluate(Scope::Holding, "holding.fall_from_peak_percent", &context),
            Err(EvalError::Unavailable { .. })
        ),
        "an instrument with no stored peak has no fall, not a zero one"
    );
    assert_eq!(
        value(Scope::Holding, "holding.reason_broken", &context),
        Value::Boolean(false),
        "a holding with no reason is not broken"
    );
}

#[test]
fn an_unread_marks_batch_leaves_both_fields_unavailable() {
    let context = HoldingValues::new(
        &positions(),
        &position(1, 1, "300", "30", "10"),
        Classification {
            kind: "stock",
            asset_class: "equity",
            region: "europe",
        },
        None,
    );

    for expression in ["holding.fall_from_peak_percent", "holding.reason_broken"] {
        assert!(
            matches!(
                evaluate(Scope::Holding, expression, &context),
                Err(EvalError::Unavailable { .. })
            ),
            "an unread mark is unknown, not a zero or a false: {expression}"
        );
    }
}
