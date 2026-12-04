//! Evaluator tests.

use std::collections::HashMap;

use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;

use super::{Context, EvalError, Value, evaluate_with};
use crate::formula::{Field, Formula, Function, Scope};

#[derive(Default)]
struct TestContext {
    fields: HashMap<Field, Value>,
    missing_function: Option<Function>,
}

impl Context for TestContext {
    fn field(&self, field: Field) -> Option<Value> {
        self.fields.get(&field).cloned()
    }

    fn portfolio(&self, function: Function, args: &[Value]) -> Option<Value> {
        if self.missing_function == Some(function) {
            return None;
        }
        let value = match (function, args) {
            (Function::AssetClassWeight | Function::AssetClassDrift, [Value::Text(key)]) => {
                match key.as_str() {
                    "Stock" => Decimal::from(40),
                    "Bond" => Decimal::from(60),
                    _ => Decimal::ZERO,
                }
            }
            (Function::RegionWeight | Function::RegionDrift, [Value::Text(key)]) => {
                match key.as_str() {
                    "Europe" => Decimal::from(25),
                    _ => Decimal::ZERO,
                }
            }
            (Function::MaxWeight, []) => Decimal::from(40),
            (Function::TopWeight, [Value::Number(count)]) => match count.to_u32() {
                Some(2..) => Decimal::from(70),
                _ => Decimal::from(40),
            },
            _ => return None,
        };
        Some(Value::Number(value))
    }
}

fn evaluate(scope: Scope, text: &str, context: &TestContext) -> Result<Value, EvalError> {
    let formula = Formula::parse(scope, text).unwrap_or_else(|error| panic!("{text}: {error}"));
    formula.evaluate(context)
}

fn value(scope: Scope, text: &str, context: &TestContext) -> Value {
    evaluate(scope, text, context).unwrap_or_else(|error| panic!("{text}: {error}"))
}

#[test]
fn decimal_arithmetic_is_exact() {
    let context = TestContext::default();

    assert_eq!(
        value(Scope::Portfolio, "0.1 + 0.2 == 0.3", &context),
        Value::Boolean(true)
    );
    assert_eq!(
        value(Scope::Portfolio, "1 + 2 * 3", &context),
        Value::Number(Decimal::from(7))
    );
    assert_eq!(
        value(Scope::Portfolio, "10 / 4", &context),
        Value::Number(Decimal::new(25, 1))
    );
    assert_eq!(
        value(Scope::Portfolio, "7 % 4", &context),
        Value::Number(Decimal::from(3))
    );
    assert_eq!(
        value(Scope::Portfolio, "-5", &context),
        Value::Number(Decimal::from(-5))
    );
}

#[test]
fn comparisons_and_booleans_hold() {
    let context = TestContext::default();
    for (text, expected) in [
        ("1 < 2", true),
        ("2 <= 2", true),
        ("3 > 2", true),
        ("3 >= 4", false),
        ("\"a\" < \"b\"", true),
        ("\"a\" == \"a\"", true),
        ("\"a\" != \"b\"", true),
        ("1 == 1", true),
        ("1 != 2", true),
        ("not (1 == 2)", true),
        ("true and false", false),
        ("true or false", true),
    ] {
        assert_eq!(
            value(Scope::Portfolio, text, &context),
            Value::Boolean(expected),
            "{text}"
        );
    }
}

#[test]
fn and_or_and_if_are_lazy() {
    let context = TestContext::default();

    assert_eq!(
        value(
            Scope::Portfolio,
            "false and portfolio.total_value > 0",
            &context
        ),
        Value::Boolean(false)
    );
    assert_eq!(
        value(
            Scope::Portfolio,
            "true or portfolio.total_value > 0",
            &context
        ),
        Value::Boolean(true)
    );
    assert_eq!(
        value(
            Scope::Portfolio,
            "if(true, 1, portfolio.total_value)",
            &context
        ),
        Value::Number(Decimal::from(1))
    );
    assert_eq!(
        value(
            Scope::Portfolio,
            "if(false, portfolio.total_value, 2)",
            &context
        ),
        Value::Number(Decimal::from(2))
    );
}

#[test]
fn a_present_field_is_read() {
    let mut context = TestContext::default();
    context.fields.insert(
        Field::HoldingWeightPercent,
        Value::Number(Decimal::new(125, 1)),
    );

    assert_eq!(
        value(Scope::Holding, "holding.weight_percent * 2", &context),
        Value::Number(Decimal::from(25))
    );
}

#[test]
fn a_missing_field_is_unavailable() {
    let error = evaluate(
        Scope::Portfolio,
        "portfolio.total_value + 1",
        &TestContext::default(),
    )
    .expect_err("the field has no value");

    assert_eq!(
        error,
        EvalError::Unavailable {
            name: "portfolio.total_value".to_owned()
        }
    );
    assert_eq!(
        evaluate(
            Scope::Holding,
            "holding.weight_percent",
            &TestContext::default()
        )
        .expect_err("the field has no value"),
        EvalError::Unavailable {
            name: "holding.weight_percent".to_owned()
        }
    );
}

#[test]
fn division_by_zero_is_refused() {
    let context = TestContext::default();
    for text in ["1 / 0", "1 % 0"] {
        assert_eq!(
            evaluate(Scope::Portfolio, text, &context).expect_err(text),
            EvalError::DivideByZero,
            "{text}"
        );
    }
}

#[test]
fn overflow_is_refused() {
    let error = evaluate(
        Scope::Portfolio,
        "79228162514264337593543950335 * 2",
        &TestContext::default(),
    )
    .expect_err("the product leaves the decimal range");

    assert_eq!(error, EvalError::Overflow);
}

#[test]
fn the_step_budget_is_enforced() {
    let formula = Formula::parse(Scope::Portfolio, "1 + 2 * 3").expect("the formula parses");
    let context = TestContext::default();

    assert_eq!(
        evaluate_with(&formula, &context, 4).expect_err("five steps do not fit"),
        EvalError::StepBudget { max: 4 }
    );
    assert_eq!(
        evaluate_with(&formula, &context, 5).expect("five steps fit"),
        Value::Number(Decimal::from(7))
    );
}

#[test]
fn built_in_functions_hold() {
    let context = TestContext::default();
    for (text, expected) in [
        ("abs(-5)", Decimal::from(5)),
        ("min(3, 1, 2)", Decimal::from(1)),
        ("max(3, 1, 2)", Decimal::from(3)),
        ("round(1.2345, 2)", Decimal::new(123, 2)),
        ("round(1.6, 0)", Decimal::from(2)),
    ] {
        assert_eq!(
            value(Scope::Portfolio, text, &context),
            Value::Number(expected),
            "{text}"
        );
    }
}

#[test]
fn portfolio_functions_use_the_context() {
    let context = TestContext::default();
    for (text, expected) in [
        ("portfolio.max_weight()", Decimal::from(40)),
        ("portfolio.top_weight(2)", Decimal::from(70)),
        ("portfolio.top_weight(1)", Decimal::from(40)),
        ("portfolio.asset_class_weight(\"Stock\")", Decimal::from(40)),
        ("portfolio.asset_class_weight(\"Cash\")", Decimal::ZERO),
        ("portfolio.region_weight(\"Europe\")", Decimal::from(25)),
        ("portfolio.asset_class_drift(\"Bond\")", Decimal::from(60)),
        ("portfolio.region_drift(\"Asia\")", Decimal::ZERO),
    ] {
        assert_eq!(
            value(Scope::Portfolio, text, &context),
            Value::Number(expected),
            "{text}"
        );
    }
}

#[test]
fn a_missing_portfolio_function_is_unavailable() {
    let context = TestContext {
        missing_function: Some(Function::MaxWeight),
        ..TestContext::default()
    };

    assert_eq!(
        evaluate(Scope::Portfolio, "portfolio.max_weight() > 10", &context)
            .expect_err("the weights are unavailable"),
        EvalError::Unavailable {
            name: "portfolio.max_weight".to_owned()
        }
    );
}
