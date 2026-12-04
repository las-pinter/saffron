//! The evaluator: one checked expression tree in, one value out.
//!
//! The parser has already resolved every name and type, so evaluation is a
//! walk over the tree with checked decimal arithmetic, a step budget, and a
//! context that supplies the portfolio's values. Nothing here touches the
//! clock, the network, or storage.

use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;

use super::ast::{BinaryOp, Expr, UnaryOp};
use super::schema::{Field, Function};
use super::{Formula, MAX_STEPS};

/// The value an expression evaluates to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// A decimal number.
    Number(Decimal),
    /// A boolean.
    Boolean(bool),
    /// A text value.
    Text(String),
}

/// Why a formula could not be evaluated.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EvalError {
    /// A field or function has no value for this portfolio.
    #[error("{name} is unavailable")]
    Unavailable {
        /// The field or function name.
        name: String,
    },
    /// A division or remainder by zero.
    #[error("the formula divides by zero")]
    DivideByZero,
    /// A number outside the decimal range.
    #[error("a number in the formula is out of range")]
    Overflow,
    /// The step budget ran out.
    #[error("the formula needs more than {max} steps")]
    StepBudget {
        /// The budget.
        max: usize,
    },
    /// An operand that does not fit its operator, which a checked formula
    /// cannot produce.
    #[error("the expression does not match its checked types")]
    TypeMismatch,
}

/// The portfolio values a formula reads.
///
/// Every method answers `None` when the data is missing, so a formula is
/// reported unavailable instead of reading a zero substitute. A portfolio
/// function over an unknown key answers a zero, not `None`.
pub trait Context {
    /// The value of `field`, or `None` when it is unavailable.
    fn field(&self, field: Field) -> Option<Value>;

    /// A portfolio function over already-evaluated `args`.
    fn portfolio(&self, function: Function, args: &[Value]) -> Option<Value>;
}

pub(crate) fn evaluate(formula: &Formula, context: &dyn Context) -> Result<Value, EvalError> {
    evaluate_with(formula, context, MAX_STEPS)
}

fn evaluate_with(
    formula: &Formula,
    context: &dyn Context,
    max_steps: usize,
) -> Result<Value, EvalError> {
    let mut evaluator = Evaluator {
        context,
        steps: 0,
        max_steps,
    };
    evaluator.expression(&formula.expression)
}

struct Evaluator<'a> {
    context: &'a dyn Context,
    steps: usize,
    max_steps: usize,
}

impl Evaluator<'_> {
    fn expression(&mut self, expression: &Expr) -> Result<Value, EvalError> {
        self.steps += 1;
        if self.steps > self.max_steps {
            return Err(EvalError::StepBudget {
                max: self.max_steps,
            });
        }
        match expression {
            Expr::Number { value, .. } => Ok(Value::Number(*value)),
            Expr::Boolean { value, .. } => Ok(Value::Boolean(*value)),
            Expr::Text { value, .. } => Ok(Value::Text(value.clone())),
            Expr::Field { field, .. } => {
                self.context
                    .field(*field)
                    .ok_or_else(|| EvalError::Unavailable {
                        name: field.name().to_owned(),
                    })
            }
            Expr::Call { function, args, .. } => self.call(*function, args),
            Expr::Unary { op, operand, .. } => {
                let value = self.expression(operand)?;
                unary(*op, value)
            }
            Expr::Binary {
                op, left, right, ..
            } => self.binary(*op, left, right),
            Expr::If {
                condition,
                then,
                otherwise,
                ..
            } => {
                if boolean(&self.expression(condition)?)? {
                    self.expression(then)
                } else {
                    self.expression(otherwise)
                }
            }
        }
    }

    fn binary(&mut self, op: BinaryOp, left: &Expr, right: &Expr) -> Result<Value, EvalError> {
        match op {
            BinaryOp::And => {
                if boolean(&self.expression(left)?)? {
                    Ok(Value::Boolean(boolean(&self.expression(right)?)?))
                } else {
                    Ok(Value::Boolean(false))
                }
            }
            BinaryOp::Or => {
                if boolean(&self.expression(left)?)? {
                    Ok(Value::Boolean(true))
                } else {
                    Ok(Value::Boolean(boolean(&self.expression(right)?)?))
                }
            }
            _ => {
                let left = self.expression(left)?;
                let right = self.expression(right)?;
                binary(op, &left, &right)
            }
        }
    }

    fn call(&mut self, function: Function, args: &[Expr]) -> Result<Value, EvalError> {
        let mut values = Vec::with_capacity(args.len());
        for arg in args {
            values.push(self.expression(arg)?);
        }
        match function {
            Function::Abs => Ok(Value::Number(abs(number(argument(&values, 0)?)?)?)),
            Function::Min | Function::Max => {
                let mut result = number(argument(&values, 0)?)?;
                for value in values.iter().skip(1) {
                    let value = number(value)?;
                    let take = if matches!(function, Function::Min) {
                        value < result
                    } else {
                        value > result
                    };
                    if take {
                        result = value;
                    }
                }
                Ok(Value::Number(result))
            }
            Function::Round => {
                let places = number(argument(&values, 1)?)?
                    .to_u32()
                    .ok_or(EvalError::TypeMismatch)?;
                Ok(Value::Number(
                    number(argument(&values, 0)?)?.round_dp(places),
                ))
            }
            _ => self
                .context
                .portfolio(function, &values)
                .ok_or_else(|| EvalError::Unavailable {
                    name: function.name().to_owned(),
                }),
        }
    }
}

fn boolean(value: &Value) -> Result<bool, EvalError> {
    match value {
        Value::Boolean(value) => Ok(*value),
        _ => Err(EvalError::TypeMismatch),
    }
}

fn argument(values: &[Value], index: usize) -> Result<&Value, EvalError> {
    values.get(index).ok_or(EvalError::TypeMismatch)
}

fn number(value: &Value) -> Result<Decimal, EvalError> {
    match value {
        Value::Number(value) => Ok(*value),
        _ => Err(EvalError::TypeMismatch),
    }
}

fn unary(op: UnaryOp, value: Value) -> Result<Value, EvalError> {
    match (op, value) {
        (UnaryOp::Negate, Value::Number(value)) => negate(value).map(Value::Number),
        (UnaryOp::Not, Value::Boolean(value)) => Ok(Value::Boolean(!value)),
        _ => Err(EvalError::TypeMismatch),
    }
}

fn binary(op: BinaryOp, left: &Value, right: &Value) -> Result<Value, EvalError> {
    match op {
        BinaryOp::Add
        | BinaryOp::Subtract
        | BinaryOp::Multiply
        | BinaryOp::Divide
        | BinaryOp::Remainder => arithmetic(op, number(left)?, number(right)?),
        BinaryOp::Equal => Ok(Value::Boolean(left == right)),
        BinaryOp::NotEqual => Ok(Value::Boolean(left != right)),
        BinaryOp::Less | BinaryOp::LessEqual | BinaryOp::Greater | BinaryOp::GreaterEqual => {
            Ok(Value::Boolean(compare(op, left, right)?))
        }
        BinaryOp::And | BinaryOp::Or => Err(EvalError::TypeMismatch),
    }
}

fn arithmetic(op: BinaryOp, left: Decimal, right: Decimal) -> Result<Value, EvalError> {
    let result = match op {
        BinaryOp::Add => left.checked_add(right),
        BinaryOp::Subtract => left.checked_sub(right),
        BinaryOp::Multiply => left.checked_mul(right),
        BinaryOp::Divide | BinaryOp::Remainder if right.is_zero() => {
            return Err(EvalError::DivideByZero);
        }
        BinaryOp::Divide => left.checked_div(right),
        BinaryOp::Remainder => left.checked_rem(right),
        _ => return Err(EvalError::TypeMismatch),
    };
    result.map(Value::Number).ok_or(EvalError::Overflow)
}

fn compare(op: BinaryOp, left: &Value, right: &Value) -> Result<bool, EvalError> {
    let ordering = match (left, right) {
        (Value::Number(left), Value::Number(right)) => left.cmp(right),
        (Value::Text(left), Value::Text(right)) => left.cmp(right),
        _ => return Err(EvalError::TypeMismatch),
    };
    Ok(match op {
        BinaryOp::Less => ordering.is_lt(),
        BinaryOp::LessEqual => ordering.is_le(),
        BinaryOp::Greater => ordering.is_gt(),
        BinaryOp::GreaterEqual => ordering.is_ge(),
        _ => return Err(EvalError::TypeMismatch),
    })
}

fn negate(value: Decimal) -> Result<Decimal, EvalError> {
    Decimal::ZERO.checked_sub(value).ok_or(EvalError::Overflow)
}

fn abs(value: Decimal) -> Result<Decimal, EvalError> {
    if value.is_sign_negative() {
        negate(value)
    } else {
        Ok(value)
    }
}

#[cfg(test)]
mod tests;
