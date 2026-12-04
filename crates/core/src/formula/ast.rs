//! The checked expression tree.

use rust_decimal::Decimal;

use super::schema::{Field, Function};

/// The type an expression evaluates to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Type {
    /// A decimal number.
    Number,
    /// A boolean.
    Boolean,
    /// A text value.
    Text,
}

impl Type {
    /// The name an error message uses.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Number => "a number",
            Self::Boolean => "a boolean",
            Self::Text => "a text",
        }
    }
}

/// A prefix operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnaryOp {
    /// `-`
    Negate,
    /// `not`
    Not,
}

impl UnaryOp {
    /// The result type, or `None` when the operand does not fit.
    pub(crate) fn result_type(self, operand: Type) -> Option<Type> {
        match self {
            Self::Negate => (operand == Type::Number).then_some(Type::Number),
            Self::Not => (operand == Type::Boolean).then_some(Type::Boolean),
        }
    }

    /// What an error says the operator needs.
    pub(crate) fn expected(self) -> &'static str {
        match self {
            Self::Negate => "a number",
            Self::Not => "a boolean",
        }
    }
}

/// An infix operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BinaryOp {
    /// `+`
    Add,
    /// `-`
    Subtract,
    /// `*`
    Multiply,
    /// `/`
    Divide,
    /// `%`
    Remainder,
    /// `==`
    Equal,
    /// `!=`
    NotEqual,
    /// `<`
    Less,
    /// `<=`
    LessEqual,
    /// `>`
    Greater,
    /// `>=`
    GreaterEqual,
    /// `and`
    And,
    /// `or`
    Or,
}

impl BinaryOp {
    /// The operator's source spelling.
    pub(crate) fn symbol(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Subtract => "-",
            Self::Multiply => "*",
            Self::Divide => "/",
            Self::Remainder => "%",
            Self::Equal => "==",
            Self::NotEqual => "!=",
            Self::Less => "<",
            Self::LessEqual => "<=",
            Self::Greater => ">",
            Self::GreaterEqual => ">=",
            Self::And => "and",
            Self::Or => "or",
        }
    }

    /// The result type, or `None` when the sides do not fit.
    pub(crate) fn result_type(self, left: Type, right: Type) -> Option<Type> {
        match self {
            Self::Add | Self::Subtract | Self::Multiply | Self::Divide | Self::Remainder => {
                (left == Type::Number && right == Type::Number).then_some(Type::Number)
            }
            Self::Equal | Self::NotEqual => (left == right
                && matches!(left, Type::Number | Type::Text))
            .then_some(Type::Boolean),
            Self::Less | Self::LessEqual | Self::Greater | Self::GreaterEqual => (left == right
                && matches!(left, Type::Number | Type::Text))
            .then_some(Type::Boolean),
            Self::And | Self::Or => {
                (left == Type::Boolean && right == Type::Boolean).then_some(Type::Boolean)
            }
        }
    }

    /// What an error says the operator needs.
    pub(crate) fn expected(self) -> &'static str {
        match self {
            Self::Add | Self::Subtract | Self::Multiply | Self::Divide | Self::Remainder => {
                "two numbers"
            }
            Self::Equal | Self::NotEqual => "two numbers or two texts of the same type",
            Self::Less | Self::LessEqual | Self::Greater | Self::GreaterEqual => {
                "two numbers or two texts"
            }
            Self::And | Self::Or => "two booleans",
        }
    }
}

/// A checked expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Expr {
    /// A number literal.
    Number {
        /// The value.
        value: Decimal,
        /// Where it sits.
        at: usize,
    },
    /// A boolean literal.
    Boolean {
        /// The value.
        value: bool,
        /// Where it sits.
        at: usize,
    },
    /// A text literal.
    Text {
        /// The value.
        value: String,
        /// Where it sits.
        at: usize,
    },
    /// A field of the scope's context.
    Field {
        /// The resolved field.
        field: Field,
        /// Where it sits.
        at: usize,
    },
    /// A call to a built-in function.
    Call {
        /// The resolved function.
        function: Function,
        /// Its arguments, in order.
        args: Vec<Self>,
        /// The result type.
        ty: Type,
        /// Where it sits.
        at: usize,
    },
    /// A prefix operation.
    Unary {
        /// The operator.
        op: UnaryOp,
        /// The operand.
        operand: Box<Self>,
        /// The result type.
        ty: Type,
        /// Where it sits.
        at: usize,
    },
    /// An infix operation.
    Binary {
        /// The operator.
        op: BinaryOp,
        /// The left side.
        left: Box<Self>,
        /// The right side.
        right: Box<Self>,
        /// The result type.
        ty: Type,
        /// Where the operator sits.
        at: usize,
    },
    /// A conditional with lazy branches.
    If {
        /// The condition.
        condition: Box<Self>,
        /// The branch taken when true.
        then: Box<Self>,
        /// The branch taken when false.
        otherwise: Box<Self>,
        /// The result type; both branches share it.
        ty: Type,
        /// Where `if` sits.
        at: usize,
    },
}

impl Expr {
    /// The type this expression evaluates to.
    #[must_use]
    pub(crate) fn ty(&self) -> Type {
        match self {
            Self::Number { .. } => Type::Number,
            Self::Boolean { .. } => Type::Boolean,
            Self::Text { .. } => Type::Text,
            Self::Field { field, .. } => field.ty(),
            Self::Call { ty, .. }
            | Self::Unary { ty, .. }
            | Self::Binary { ty, .. }
            | Self::If { ty, .. } => *ty,
        }
    }

    /// Where the expression starts.
    #[must_use]
    pub(crate) fn at(&self) -> usize {
        match self {
            Self::Number { at, .. }
            | Self::Boolean { at, .. }
            | Self::Text { at, .. }
            | Self::Field { at, .. }
            | Self::Call { at, .. }
            | Self::Unary { at, .. }
            | Self::Binary { at, .. }
            | Self::If { at, .. } => *at,
        }
    }

    /// The tree's depth, counting this node.
    #[must_use]
    pub(crate) fn depth(&self) -> usize {
        match self {
            Self::Number { .. } | Self::Boolean { .. } | Self::Text { .. } | Self::Field { .. } => {
                1
            }
            Self::Call { args, .. } => 1 + args.iter().map(Self::depth).max().unwrap_or(0),
            Self::Unary { operand, .. } => 1 + operand.depth(),
            Self::Binary { left, right, .. } => 1 + left.depth().max(right.depth()),
            Self::If {
                condition,
                then,
                otherwise,
                ..
            } => 1 + condition.depth().max(then.depth()).max(otherwise.depth()),
        }
    }
}
