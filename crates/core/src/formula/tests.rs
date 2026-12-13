//! Parser, type checker, and limit tests.

use rust_decimal::Decimal;

use super::ast::{BinaryOp, Expr, Type, UnaryOp};
use super::schema::{Field, Function};
use super::{Formula, FormulaError, Scope};

fn parse(scope: Scope, text: &str) -> Formula {
    Formula::parse(scope, text).unwrap_or_else(|error| panic!("{text}: {error}"))
}

fn refused(scope: Scope, text: &str) -> FormulaError {
    Formula::parse(scope, text).expect_err(text)
}

fn binary(formula: &Formula) -> (&BinaryOp, &Expr, &Expr) {
    let Expr::Binary {
        op, left, right, ..
    } = &formula.expression
    else {
        panic!("expected a binary expression: {:?}", formula.expression);
    };
    (op, left, right)
}

#[test]
fn scope_names_round_trip() {
    assert_eq!(Scope::parse("portfolio"), Some(Scope::Portfolio));
    assert_eq!(Scope::parse("holding"), Some(Scope::Holding));
    assert_eq!(Scope::parse("other"), None);
    assert_eq!(Scope::Portfolio.as_str(), "portfolio");
    assert_eq!(Scope::Holding.as_str(), "holding");
}

#[test]
fn a_holding_formula_parses() {
    let formula = parse(Scope::Holding, "holding.weight_percent > 10");
    let (op, left, right) = binary(&formula);

    assert_eq!(op, &BinaryOp::Greater);
    assert!(matches!(
        left,
        Expr::Field {
            field: Field::HoldingWeightPercent,
            ..
        }
    ));
    assert!(matches!(right, Expr::Number { value, .. } if *value == Decimal::from(10)));
    assert_eq!(formula.scope(), Scope::Holding);
}

#[test]
fn arithmetic_precedence_holds() {
    let formula = parse(Scope::Portfolio, "1 + 2 * 3");
    let (op, _left, right) = binary(&formula);

    assert_eq!(op, &BinaryOp::Add);
    assert!(matches!(
        right,
        Expr::Binary {
            op: BinaryOp::Multiply,
            ..
        }
    ));
}

#[test]
fn subtraction_is_left_associative() {
    let formula = parse(Scope::Portfolio, "1 - 2 - 3");
    let (op, left, _right) = binary(&formula);

    assert_eq!(op, &BinaryOp::Subtract);
    assert!(matches!(
        left,
        Expr::Binary {
            op: BinaryOp::Subtract,
            ..
        }
    ));
}

#[test]
fn or_binds_looser_than_and() {
    let formula = parse(Scope::Portfolio, "1 < 2 or 1 < 2 and 1 > 0");
    let (op, _left, right) = binary(&formula);

    assert_eq!(op, &BinaryOp::Or);
    assert!(matches!(
        right,
        Expr::Binary {
            op: BinaryOp::And,
            ..
        }
    ));
}

#[test]
fn not_binds_tighter_than_and() {
    let formula = parse(Scope::Portfolio, "not true and false");
    let (op, left, _right) = binary(&formula);

    assert_eq!(op, &BinaryOp::And);
    assert!(matches!(
        left,
        Expr::Unary {
            op: UnaryOp::Not,
            ty: Type::Boolean,
            ..
        }
    ));
}

#[test]
fn not_negates_a_comparison() {
    let formula = parse(Scope::Portfolio, "not (portfolio.twr_percent > 0)");

    assert!(matches!(
        &formula.expression,
        Expr::Unary {
            op: UnaryOp::Not,
            ty: Type::Boolean,
            ..
        }
    ));
}

#[test]
fn the_remaining_operators_parse() {
    for text in [
        "portfolio.twr_percent <= 5",
        "portfolio.twr_percent >= 5",
        "portfolio.total_value / 2 > 0",
        "portfolio.total_value % 2 == 0",
        "true or false",
    ] {
        parse(Scope::Portfolio, text);
    }

    let formula = parse(Scope::Portfolio, "2 * 3 / 4 % 5 > 0");
    let (_op, left, _right) = binary(&formula);
    let Expr::Binary {
        op: BinaryOp::Remainder,
        left: remainder_left,
        ..
    } = left
    else {
        panic!("expected a remainder: {left:?}");
    };
    assert!(matches!(
        &**remainder_left,
        Expr::Binary {
            op: BinaryOp::Divide,
            ..
        }
    ));
}

#[test]
fn and_binds_looser_than_comparison() {
    let formula = parse(
        Scope::Portfolio,
        "portfolio.twr_percent > 0 and portfolio.cash_value > 0",
    );
    let (op, left, right) = binary(&formula);

    assert_eq!(op, &BinaryOp::And);
    assert!(matches!(
        left,
        Expr::Binary {
            op: BinaryOp::Greater,
            ..
        }
    ));
    assert!(matches!(
        right,
        Expr::Binary {
            op: BinaryOp::Greater,
            ..
        }
    ));
}

#[test]
fn an_if_is_a_typed_expression() {
    let formula = parse(Scope::Portfolio, "if(portfolio.twr_percent > 0, 1, 0)");

    assert!(matches!(
        &formula.expression,
        Expr::If {
            ty: Type::Number,
            ..
        }
    ));
}

#[test]
fn a_text_argument_parses() {
    let formula = parse(
        Scope::Portfolio,
        "portfolio.asset_class_weight(\"Stock\") > 30",
    );
    let (_op, left, _right) = binary(&formula);
    let Expr::Call { function, args, .. } = left else {
        panic!("expected a call: {left:?}");
    };

    assert_eq!(function, &Function::AssetClassWeight);
    assert!(matches!(&args[0], Expr::Text { value, .. } if value == "Stock"));
}

#[test]
fn a_text_escape_parses() {
    let formula = parse(Scope::Portfolio, "portfolio.region_weight(\"A\\\"B\") > 0");
    let (_op, left, _right) = binary(&formula);
    let Expr::Call { args, .. } = left else {
        panic!("expected a call: {left:?}");
    };

    assert!(matches!(&args[0], Expr::Text { value, .. } if value == "A\"B"));
}

#[test]
fn generic_functions_parse() {
    for text in [
        "abs(portfolio.day_change_percent) > 1",
        "min(portfolio.twr_percent, portfolio.xirr_percent) > 0",
        "max(portfolio.twr_percent, 1, 2) > 0",
        "round(portfolio.twr_percent, 2) > 0",
        "portfolio.max_weight() > 10",
        "portfolio.top_weight(3) > 50",
    ] {
        parse(Scope::Portfolio, text);
    }
    parse(Scope::Holding, "abs(holding.weight_percent) > 1");
}

#[test]
fn text_comparisons_parse() {
    parse(Scope::Portfolio, "portfolio.base_currency == \"EUR\"");
    parse(Scope::Holding, "holding.instrument_kind == \"Stock\"");
    parse(Scope::Holding, "holding.asset_class != \"Bond\"");
}

#[test]
fn every_documented_portfolio_field_parses() {
    for (name, field, ty) in [
        (
            "portfolio.total_value",
            Field::PortfolioTotalValue,
            Type::Number,
        ),
        (
            "portfolio.cash_value",
            Field::PortfolioCashValue,
            Type::Number,
        ),
        (
            "portfolio.invested_value",
            Field::PortfolioInvestedValue,
            Type::Number,
        ),
        (
            "portfolio.day_change_value",
            Field::PortfolioDayChangeValue,
            Type::Number,
        ),
        (
            "portfolio.day_change_percent",
            Field::PortfolioDayChangePercent,
            Type::Number,
        ),
        (
            "portfolio.holdings_count",
            Field::PortfolioHoldingsCount,
            Type::Number,
        ),
        (
            "portfolio.twr_percent",
            Field::PortfolioTwrPercent,
            Type::Number,
        ),
        (
            "portfolio.xirr_percent",
            Field::PortfolioXirrPercent,
            Type::Number,
        ),
        (
            "portfolio.benchmark_percent",
            Field::PortfolioBenchmarkPercent,
            Type::Number,
        ),
        (
            "portfolio.benchmark_gap_pp",
            Field::PortfolioBenchmarkGapPp,
            Type::Number,
        ),
        (
            "portfolio.base_currency",
            Field::PortfolioBaseCurrency,
            Type::Text,
        ),
    ] {
        let formula = parse(Scope::Portfolio, name);
        assert!(
            matches!(&formula.expression, Expr::Field { field: parsed, .. } if *parsed == field),
            "{name}"
        );
        assert_eq!(formula.expression.ty(), ty, "{name}");
    }
}

#[test]
fn every_documented_holding_field_parses() {
    for (name, field, ty) in [
        ("holding.value_base", Field::HoldingValueBase, Type::Number),
        (
            "holding.weight_percent",
            Field::HoldingWeightPercent,
            Type::Number,
        ),
        (
            "holding.day_change_value_base",
            Field::HoldingDayChangeValueBase,
            Type::Number,
        ),
        (
            "holding.day_change_percent",
            Field::HoldingDayChangePercent,
            Type::Number,
        ),
        ("holding.quantity", Field::HoldingQuantity, Type::Number),
        (
            "holding.unrealised_percent",
            Field::HoldingUnrealisedPercent,
            Type::Number,
        ),
        (
            "holding.cost_basis_account",
            Field::HoldingCostBasisAccount,
            Type::Number,
        ),
        (
            "holding.average_cost_account",
            Field::HoldingAverageCostAccount,
            Type::Number,
        ),
        (
            "holding.unrealised_account",
            Field::HoldingUnrealisedAccount,
            Type::Number,
        ),
        (
            "holding.average_cost_instrument",
            Field::HoldingAverageCostInstrument,
            Type::Number,
        ),
        (
            "holding.latest_price",
            Field::HoldingLatestPrice,
            Type::Number,
        ),
        (
            "holding.account_currency",
            Field::HoldingAccountCurrency,
            Type::Text,
        ),
        (
            "holding.instrument_currency",
            Field::HoldingInstrumentCurrency,
            Type::Text,
        ),
        (
            "holding.instrument_kind",
            Field::HoldingInstrumentKind,
            Type::Text,
        ),
        ("holding.asset_class", Field::HoldingAssetClass, Type::Text),
        ("holding.region", Field::HoldingRegion, Type::Text),
        (
            "holding.fall_from_peak_percent",
            Field::HoldingFallFromPeakPercent,
            Type::Number,
        ),
        (
            "holding.reason_broken",
            Field::HoldingReasonBroken,
            Type::Boolean,
        ),
    ] {
        let formula = parse(Scope::Holding, name);
        assert!(
            matches!(&formula.expression, Expr::Field { field: parsed, .. } if *parsed == field),
            "{name}"
        );
        assert_eq!(formula.expression.ty(), ty, "{name}");
    }
}

#[test]
fn every_documented_function_parses() {
    for (text, function) in [
        ("abs(1)", Function::Abs),
        ("min(1, 2)", Function::Min),
        ("max(1, 2)", Function::Max),
        ("round(1, 2)", Function::Round),
        (
            "portfolio.asset_class_weight(\"Stock\")",
            Function::AssetClassWeight,
        ),
        (
            "portfolio.region_weight(\"Europe\")",
            Function::RegionWeight,
        ),
        (
            "portfolio.asset_class_drift(\"Stock\")",
            Function::AssetClassDrift,
        ),
        ("portfolio.region_drift(\"Europe\")", Function::RegionDrift),
        ("portfolio.max_weight()", Function::MaxWeight),
        ("portfolio.top_weight(3)", Function::TopWeight),
    ] {
        let formula = parse(Scope::Portfolio, text);
        assert!(
            matches!(&formula.expression, Expr::Call { function: parsed, .. } if *parsed == function),
            "{text}"
        );
        assert_eq!(formula.expression.ty(), Type::Number, "{text}");
    }
}

#[test]
fn unknown_fields_are_refused() {
    assert!(matches!(
        refused(Scope::Holding, "holding.nope > 1"),
        FormulaError::UnknownField { .. }
    ));
    assert!(matches!(
        refused(Scope::Portfolio, "portfolio.nope > 1"),
        FormulaError::UnknownField { .. }
    ));
}

#[test]
fn a_field_of_the_other_scope_is_refused() {
    let error = refused(Scope::Portfolio, "holding.weight_percent > 1");
    assert!(matches!(error, FormulaError::FieldNotInScope { .. }));

    let error = refused(Scope::Holding, "portfolio.twr_percent > 1");
    assert!(matches!(error, FormulaError::FieldNotInScope { .. }));
}

#[test]
fn a_portfolio_function_in_a_holding_formula_is_refused() {
    let error = refused(Scope::Holding, "portfolio.max_weight() > 1");

    assert!(matches!(error, FormulaError::FunctionNotInScope { .. }));
}

#[test]
fn unknown_functions_are_refused() {
    assert!(matches!(
        refused(Scope::Portfolio, "nope(1) > 1"),
        FormulaError::UnknownFunction { .. }
    ));
    assert!(matches!(
        refused(Scope::Holding, "holding.weight_percent(1) > 1"),
        FormulaError::UnknownFunction { .. }
    ));
}

#[test]
fn wrong_arity_is_refused() {
    for text in [
        "abs(1, 2)",
        "min(1)",
        "max()",
        "round(1)",
        "portfolio.max_weight(1)",
        "portfolio.top_weight()",
        "portfolio.asset_class_weight()",
    ] {
        assert!(
            matches!(
                refused(Scope::Portfolio, text),
                FormulaError::WrongArity { .. }
            ),
            "{text}"
        );
    }
}

#[test]
fn type_mismatches_are_refused() {
    for text in [
        "1 + \"x\"",
        "-true",
        "not 1",
        "1 < \"x\"",
        "1 < 2 < 3",
        "if(1, 2, 3)",
        "if(true, 1, \"x\")",
        "true == false",
        "abs(\"x\")",
        "portfolio.asset_class_weight(1)",
        "portfolio.top_weight(\"x\")",
    ] {
        let error = refused(Scope::Portfolio, text);
        assert!(
            matches!(
                error,
                FormulaError::TypeMismatch { .. } | FormulaError::OperatorTypeMismatch { .. }
            ),
            "{text}: {error}"
        );
    }
}

#[test]
fn round_needs_a_literal_place_count_in_range() {
    assert!(matches!(
        refused(
            Scope::Holding,
            "round(holding.weight_percent, holding.day_change_percent)"
        ),
        FormulaError::InvalidRoundPlaces { .. }
    ));
    for text in [
        "round(1, 9)",
        "round(1, 1.5)",
        "round(1, 8.9)",
        "round(1, -1)",
        "round(1, 1 + 1)",
    ] {
        assert!(
            matches!(
                refused(Scope::Portfolio, text),
                FormulaError::InvalidRoundPlaces { .. }
            ),
            "{text}"
        );
    }
    parse(Scope::Portfolio, "round(1, 0)");
    parse(Scope::Portfolio, "round(1, 8)");
}

#[test]
fn trailing_tokens_are_refused() {
    assert!(matches!(
        refused(Scope::Portfolio, "1 2"),
        FormulaError::TrailingToken { .. }
    ));
    assert!(matches!(
        refused(Scope::Portfolio, "1 +"),
        FormulaError::UnexpectedToken { .. }
    ));
}

#[test]
fn lexer_errors_are_refused() {
    for (text, expected) in [
        ("@", "invalid_expression"),
        ("\"abc", "invalid_expression"),
        ("1.2.3", "invalid_expression"),
        ("a..b", "invalid_expression"),
        ("=", "invalid_expression"),
        ("1 && 2", "invalid_expression"),
    ] {
        assert_eq!(refused(Scope::Portfolio, text).code(), expected, "{text}");
    }
}

#[test]
fn an_empty_formula_is_refused() {
    assert!(matches!(refused(Scope::Portfolio, ""), FormulaError::Empty));
    assert!(matches!(
        refused(Scope::Portfolio, "   "),
        FormulaError::Empty
    ));
}

#[test]
fn the_character_limit_is_enforced() {
    let long = "1".to_owned() + &"+1".repeat(1_000);

    assert_eq!(long.chars().count(), 2_001);
    assert!(matches!(
        refused(Scope::Portfolio, &long),
        FormulaError::TooLong { max: 2_000 }
    ));

    let at_limit = " ".repeat(1_999) + "1";
    assert_eq!(at_limit.chars().count(), 2_000);
    parse(Scope::Portfolio, &at_limit);

    let over = " ".repeat(2_000) + "1";
    assert!(matches!(
        refused(Scope::Portfolio, &over),
        FormulaError::TooLong { max: 2_000 }
    ));
    assert!(matches!(
        refused(Scope::Portfolio, &" ".repeat(2_001)),
        FormulaError::TooLong { max: 2_000 }
    ));
}

#[test]
fn the_depth_limit_is_enforced() {
    let deep = "-".repeat(33) + "1";
    let allowed = "-".repeat(31) + "1";

    assert!(matches!(
        refused(Scope::Portfolio, &deep),
        FormulaError::TooDeep { max: 32 }
    ));
    let formula = parse(Scope::Portfolio, &allowed);
    assert!(matches!(
        &formula.expression,
        Expr::Unary {
            op: UnaryOp::Negate,
            ..
        }
    ));

    let flat = vec!["1"; 33].join("+");
    let flat_allowed = vec!["1"; 32].join("+");
    assert!(matches!(
        refused(Scope::Portfolio, &flat),
        FormulaError::TooDeep { max: 32 }
    ));
    parse(Scope::Portfolio, &flat_allowed);
}

#[test]
fn nesting_is_bounded_before_the_tree_is_built() {
    let deep = "(".repeat(33) + "1" + &")".repeat(33);
    let allowed = "(".repeat(31) + "1" + &")".repeat(31);

    assert!(matches!(
        refused(Scope::Portfolio, &deep),
        FormulaError::TooDeep { max: 32 }
    ));
    parse(Scope::Portfolio, &allowed);
}

#[test]
fn a_negated_number_parses() {
    let formula = parse(Scope::Holding, "-holding.unrealised_percent > 10");
    let (_op, left, _right) = binary(&formula);

    assert!(matches!(
        left,
        Expr::Unary {
            op: UnaryOp::Negate,
            ..
        }
    ));
}
