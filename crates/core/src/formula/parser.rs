//! The precedence parser and its type checks.

use rust_decimal::prelude::ToPrimitive;

use super::ast::{BinaryOp, Expr, Type, UnaryOp};
use super::error::{FormulaError, Result};
use super::lexer::{Token, TokenKind, lex};
use super::schema::{Field, FieldLookup, Function};
use super::{Formula, MAX_CHARS, MAX_DEPTH, Scope};

/// The largest place count `round` accepts.
const MAX_ROUND_PLACES: u32 = 8;
/// How tightly a prefix operator binds.
const UNARY_BP: u8 = 6;

pub(crate) fn parse(scope: Scope, text: &str) -> Result<Formula> {
    if text.chars().count() > MAX_CHARS {
        return Err(FormulaError::TooLong { max: MAX_CHARS });
    }
    if text.trim().is_empty() {
        return Err(FormulaError::Empty);
    }
    let tokens = lex(text)?;
    let mut parser = Parser {
        tokens,
        at: 0,
        scope,
    };
    let expression = parser.expression(0, 1)?;
    let token = parser.peek();
    if !matches!(&token.kind, TokenKind::Eof) {
        return Err(FormulaError::TrailingToken {
            found: token.kind.label().to_owned(),
            at: token.at,
        });
    }
    if expression.depth() > MAX_DEPTH {
        return Err(FormulaError::TooDeep { max: MAX_DEPTH });
    }
    Ok(Formula { scope, expression })
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    scope: Scope,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.at]
    }

    fn advance(&mut self) -> Token {
        let token = self.tokens[self.at].clone();
        if self.at + 1 < self.tokens.len() {
            self.at += 1;
        }
        token
    }

    fn expression(&mut self, min_bp: u8, depth: usize) -> Result<Expr> {
        if depth > MAX_DEPTH {
            return Err(FormulaError::TooDeep { max: MAX_DEPTH });
        }
        let mut left = self.prefix(depth)?;
        while let Some((op, lbp, rbp)) = infix(&self.peek().kind) {
            if lbp < min_bp {
                break;
            }
            let at = self.advance().at;
            let right = self.expression(rbp, depth + 1)?;
            let (left_ty, right_ty) = (left.ty(), right.ty());
            let ty =
                op.result_type(left_ty, right_ty)
                    .ok_or(FormulaError::OperatorTypeMismatch {
                        operator: op.symbol(),
                        expected: op.expected(),
                        left: left_ty.name(),
                        right: right_ty.name(),
                        at,
                    })?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
                ty,
                at,
            };
        }
        Ok(left)
    }

    fn prefix(&mut self, depth: usize) -> Result<Expr> {
        let token = self.advance();
        match token.kind {
            TokenKind::Number(value) => Ok(Expr::Number {
                value,
                at: token.at,
            }),
            TokenKind::Text(value) => Ok(Expr::Text {
                value,
                at: token.at,
            }),
            TokenKind::True => Ok(Expr::Boolean {
                value: true,
                at: token.at,
            }),
            TokenKind::False => Ok(Expr::Boolean {
                value: false,
                at: token.at,
            }),
            TokenKind::Ident(name) => self.identifier(name, token.at, depth),
            TokenKind::Minus => self.unary(UnaryOp::Negate, token.at, depth),
            TokenKind::Not => self.unary(UnaryOp::Not, token.at, depth),
            TokenKind::LParen => {
                let expression = self.expression(0, depth + 1)?;
                self.expect(&TokenKind::RParen, "`)`")?;
                Ok(expression)
            }
            TokenKind::If => self.if_expression(token.at, depth),
            other => Err(FormulaError::UnexpectedToken {
                expected: "a value",
                found: other.label().to_owned(),
                at: token.at,
            }),
        }
    }

    fn unary(&mut self, op: UnaryOp, at: usize, depth: usize) -> Result<Expr> {
        let operand = self.expression(UNARY_BP, depth + 1)?;
        let operand_ty = operand.ty();
        let ty = op
            .result_type(operand_ty)
            .ok_or(FormulaError::TypeMismatch {
                expected: op.expected(),
                found: operand_ty.name(),
                at: operand.at(),
            })?;
        Ok(Expr::Unary {
            op,
            operand: Box::new(operand),
            ty,
            at,
        })
    }

    fn identifier(&mut self, name: String, at: usize, depth: usize) -> Result<Expr> {
        if matches!(&self.peek().kind, TokenKind::LParen) {
            return self.call(name, at, depth);
        }
        match Field::lookup(self.scope, &name) {
            FieldLookup::Found(field) => Ok(Expr::Field { field, at }),
            FieldLookup::WrongScope(belongs) => Err(FormulaError::FieldNotInScope {
                name,
                belongs: belongs.as_str(),
                scope: self.scope.as_str(),
                at,
            }),
            FieldLookup::Unknown => Err(FormulaError::UnknownField { name, at }),
        }
    }

    fn call(&mut self, name: String, at: usize, depth: usize) -> Result<Expr> {
        let Some(function) = Function::parse(&name) else {
            return Err(FormulaError::UnknownFunction { name, at });
        };
        if let Some(needed) = function.scope().filter(|needed| *needed != self.scope) {
            return Err(FormulaError::FunctionNotInScope {
                name,
                belongs: needed.as_str(),
                scope: self.scope.as_str(),
                at,
            });
        }
        self.expect(&TokenKind::LParen, "`(`")?;
        let mut args = Vec::new();
        if !matches!(&self.peek().kind, TokenKind::RParen) {
            loop {
                args.push(self.expression(0, depth + 1)?);
                if !matches!(&self.peek().kind, TokenKind::Comma) {
                    break;
                }
                self.advance();
            }
        }
        self.expect(&TokenKind::RParen, "`)`")?;
        let arity = function.arity();
        if !arity.accepts(args.len()) {
            return Err(FormulaError::WrongArity {
                name,
                expected: arity.describe(),
                found: args.len(),
                at,
            });
        }
        Self::check_arguments(function, &args)?;
        Ok(Expr::Call {
            function,
            args,
            ty: Type::Number,
            at,
        })
    }

    fn check_arguments(function: Function, args: &[Expr]) -> Result<()> {
        match function {
            Function::Abs | Function::Min | Function::Max => {
                for arg in args {
                    expect_type(arg, Type::Number)?;
                }
            }
            Function::Round => {
                expect_type(&args[0], Type::Number)?;
                let places = match &args[1] {
                    Expr::Number { value, .. } if value.fract().is_zero() => {
                        value.to_u32().filter(|places| *places <= MAX_ROUND_PLACES)
                    }
                    _ => None,
                };
                if places.is_none() {
                    return Err(FormulaError::InvalidRoundPlaces {
                        max: MAX_ROUND_PLACES,
                        at: args[1].at(),
                    });
                }
            }
            Function::AssetClassWeight
            | Function::RegionWeight
            | Function::AssetClassDrift
            | Function::RegionDrift => expect_type(&args[0], Type::Text)?,
            Function::MaxWeight => {}
            Function::TopWeight => expect_type(&args[0], Type::Number)?,
        }
        Ok(())
    }

    fn if_expression(&mut self, at: usize, depth: usize) -> Result<Expr> {
        self.expect(&TokenKind::LParen, "`(`")?;
        let condition = self.expression(0, depth + 1)?;
        self.expect(&TokenKind::Comma, "`,`")?;
        let then = self.expression(0, depth + 1)?;
        self.expect(&TokenKind::Comma, "`,`")?;
        let otherwise = self.expression(0, depth + 1)?;
        self.expect(&TokenKind::RParen, "`)`")?;
        if condition.ty() != Type::Boolean {
            return Err(FormulaError::TypeMismatch {
                expected: "a boolean",
                found: condition.ty().name(),
                at: condition.at(),
            });
        }
        if then.ty() != otherwise.ty() {
            return Err(FormulaError::TypeMismatch {
                expected: then.ty().name(),
                found: otherwise.ty().name(),
                at: otherwise.at(),
            });
        }
        let ty = then.ty();
        Ok(Expr::If {
            condition: Box::new(condition),
            then: Box::new(then),
            otherwise: Box::new(otherwise),
            ty,
            at,
        })
    }

    fn expect(&mut self, kind: &TokenKind, expected: &'static str) -> Result<()> {
        let token = self.advance();
        if &token.kind == kind {
            Ok(())
        } else {
            Err(FormulaError::UnexpectedToken {
                expected,
                found: token.kind.label().to_owned(),
                at: token.at,
            })
        }
    }
}

fn expect_type(expression: &Expr, expected: Type) -> Result<()> {
    if expression.ty() == expected {
        Ok(())
    } else {
        Err(FormulaError::TypeMismatch {
            expected: expected.name(),
            found: expression.ty().name(),
            at: expression.at(),
        })
    }
}

fn infix(kind: &TokenKind) -> Option<(BinaryOp, u8, u8)> {
    match kind {
        TokenKind::Or => Some((BinaryOp::Or, 1, 2)),
        TokenKind::And => Some((BinaryOp::And, 2, 3)),
        TokenKind::Equal => Some((BinaryOp::Equal, 3, 4)),
        TokenKind::NotEqual => Some((BinaryOp::NotEqual, 3, 4)),
        TokenKind::Less => Some((BinaryOp::Less, 3, 4)),
        TokenKind::LessEqual => Some((BinaryOp::LessEqual, 3, 4)),
        TokenKind::Greater => Some((BinaryOp::Greater, 3, 4)),
        TokenKind::GreaterEqual => Some((BinaryOp::GreaterEqual, 3, 4)),
        TokenKind::Plus => Some((BinaryOp::Add, 4, 5)),
        TokenKind::Minus => Some((BinaryOp::Subtract, 4, 5)),
        TokenKind::Star => Some((BinaryOp::Multiply, 5, 6)),
        TokenKind::Slash => Some((BinaryOp::Divide, 5, 6)),
        TokenKind::Percent => Some((BinaryOp::Remainder, 5, 6)),
        _ => None,
    }
}
