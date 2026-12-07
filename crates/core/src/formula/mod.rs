//! Safe, deterministic formulas over a portfolio snapshot.
//!
//! A formula is a small expression language, not a script: it has no loops,
//! functions of its own, I/O, or clock. The parser checks every field and
//! function against the chosen scope before a formula can be stored, so an
//! unknown name is a save-time error rather than a runtime surprise.
//!
//! ```text
//! holding.weight_percent > 10 and holding.unrealised_percent < 0
//! portfolio.twr_percent - portfolio.benchmark_percent > 2
//! round(portfolio.cash_value / portfolio.total_value * 100, 1) > 20
//! ```

mod ast;
mod error;
mod eval;
mod lexer;
mod parser;
mod schema;

#[cfg(test)]
mod tests;

pub use error::FormulaError;
pub use eval::{Context, EvalError, Value};
pub use schema::{Field, Function};

/// The names of the fields `scope` may read, in table order.
#[must_use]
pub fn fields(scope: Scope) -> Vec<&'static str> {
    schema::field_names(scope)
}

/// The signatures of the functions `scope` may call, in table order.
#[must_use]
pub fn function_signatures(scope: Scope) -> Vec<&'static str> {
    schema::function_signatures(scope)
}

/// The longest expression accepted, in characters.
pub const MAX_CHARS: usize = 2_000;
/// The deepest expression tree and parse nesting accepted.
pub const MAX_DEPTH: usize = 32;
/// The most evaluation steps one formula may take.
pub const MAX_STEPS: usize = 10_000;

/// What a formula is allowed to see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// One portfolio's aggregate values.
    Portfolio,
    /// One holding at a time.
    Holding,
}

impl Scope {
    /// The stored name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Portfolio => "portfolio",
            Self::Holding => "holding",
        }
    }

    /// The scope named `text`, if there is one.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "portfolio" => Some(Self::Portfolio),
            "holding" => Some(Self::Holding),
            _ => None,
        }
    }
}

/// A parsed formula, ready to check again or evaluate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Formula {
    scope: Scope,
    expression: ast::Expr,
}

impl Formula {
    /// Parses and type-checks `text` for `scope`.
    ///
    /// Every field and function is resolved here; the formula cannot name an
    /// unknown one. The expression is also bounded in length and depth before
    /// it can be stored.
    pub fn parse(scope: Scope, text: &str) -> Result<Self, FormulaError> {
        parser::parse(scope, text)
    }

    /// The scope this formula was checked against.
    #[must_use]
    pub fn scope(&self) -> Scope {
        self.scope
    }

    /// Evaluates the formula against `context`.
    ///
    /// A field or portfolio function without data answers `Unavailable`; it
    /// is never replaced with a zero.
    pub fn evaluate(&self, context: &dyn Context) -> Result<Value, EvalError> {
        eval::evaluate(self, context)
    }
}
