//! Why a formula could not be accepted.

/// A formula result.
pub(crate) type Result<T> = std::result::Result<T, FormulaError>;

/// Why a formula is not valid.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FormulaError {
    /// The text is empty or only whitespace.
    #[error("the formula is empty")]
    Empty,
    /// The text is over the character limit.
    #[error("the formula is longer than {max} characters")]
    TooLong {
        /// The limit.
        max: usize,
    },
    /// The expression tree is over the depth limit.
    #[error("the formula nests deeper than {max} levels")]
    TooDeep {
        /// The limit.
        max: usize,
    },
    /// A character that starts no token.
    #[error("unexpected character `{found}` at {at}")]
    UnexpectedChar {
        /// The character.
        found: char,
        /// Where it sits.
        at: usize,
    },
    /// A number literal that `rust_decimal` refuses.
    #[error("`{text}` is not a number at {at}")]
    InvalidNumber {
        /// The literal.
        text: String,
        /// Where it sits.
        at: usize,
    },
    /// A text literal without its closing quote.
    #[error("the text at {at} has no closing quote")]
    UnterminatedText {
        /// Where the text starts.
        at: usize,
    },
    /// A backslash escape other than `\"` or `\\`.
    #[error("`\\{found}` is not an escape at {at}")]
    InvalidEscape {
        /// The character after the backslash.
        found: char,
        /// Where the backslash sits.
        at: usize,
    },
    /// A dotted name with an empty part.
    #[error("`{text}` is not a field name at {at}")]
    InvalidIdentifier {
        /// The name.
        text: String,
        /// Where it sits.
        at: usize,
    },
    /// A token where the grammar expected another.
    #[error("expected {expected} at {at}, found {found}")]
    UnexpectedToken {
        /// What the grammar wanted.
        expected: &'static str,
        /// What it found.
        found: String,
        /// Where it sits.
        at: usize,
    },
    /// A name that is not a field.
    #[error("unknown field `{name}` at {at}")]
    UnknownField {
        /// The name.
        name: String,
        /// Where it sits.
        at: usize,
    },
    /// A field that belongs to the other scope.
    #[error("`{name}` is a {belongs} field, not a {scope} one, at {at}")]
    FieldNotInScope {
        /// The name.
        name: String,
        /// The scope it belongs to.
        belongs: &'static str,
        /// The scope of this formula.
        scope: &'static str,
        /// Where it sits.
        at: usize,
    },
    /// A name that is not a function.
    #[error("unknown function `{name}` at {at}")]
    UnknownFunction {
        /// The name.
        name: String,
        /// Where it sits.
        at: usize,
    },
    /// A function that belongs to the other scope.
    #[error("`{name}` is a {belongs} function, not a {scope} one, at {at}")]
    FunctionNotInScope {
        /// The name.
        name: String,
        /// The scope it belongs to.
        belongs: &'static str,
        /// The scope of this formula.
        scope: &'static str,
        /// Where it sits.
        at: usize,
    },
    /// A function called with the wrong number of arguments.
    #[error("`{name}` takes {expected}, not {found}, at {at}")]
    WrongArity {
        /// The function.
        name: String,
        /// What it takes.
        expected: &'static str,
        /// How many it got.
        found: usize,
        /// Where it sits.
        at: usize,
    },
    /// An operand or argument of the wrong type.
    #[error("expected {expected} at {at}, found {found}")]
    TypeMismatch {
        /// What the grammar wanted.
        expected: &'static str,
        /// What it found.
        found: &'static str,
        /// Where it sits.
        at: usize,
    },
    /// An operator whose two sides do not fit together.
    #[error("`{operator}` at {at} needs {expected}, found {left} and {right}")]
    OperatorTypeMismatch {
        /// The operator.
        operator: &'static str,
        /// What it needs.
        expected: &'static str,
        /// The left side.
        left: &'static str,
        /// The right side.
        right: &'static str,
        /// Where the operator sits.
        at: usize,
    },
    /// `round` with a non-literal or out-of-range place count.
    #[error("`round` needs an integer literal from 0 to {max} for its places at {at}")]
    InvalidRoundPlaces {
        /// The largest accepted place count.
        max: u32,
        /// Where the second argument sits.
        at: usize,
    },
    /// Text after the expression.
    #[error("unexpected {found} after the formula at {at}")]
    TrailingToken {
        /// What followed.
        found: String,
        /// Where it sits.
        at: usize,
    },
}

impl FormulaError {
    /// The API code a server reports for this error.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::TooLong { .. } => "formula_too_long",
            Self::TooDeep { .. } => "formula_too_deep",
            Self::UnknownField { .. } | Self::FieldNotInScope { .. } => "unknown_field",
            Self::UnknownFunction { .. } => "unknown_function",
            Self::FunctionNotInScope { .. } => "wrong_scope",
            Self::WrongArity { .. } => "wrong_arguments",
            Self::TypeMismatch { .. } | Self::OperatorTypeMismatch { .. } => "type_mismatch",
            Self::InvalidRoundPlaces { .. } => "invalid_round_places",
            Self::Empty
            | Self::UnexpectedChar { .. }
            | Self::InvalidNumber { .. }
            | Self::UnterminatedText { .. }
            | Self::InvalidEscape { .. }
            | Self::InvalidIdentifier { .. }
            | Self::UnexpectedToken { .. }
            | Self::TrailingToken { .. } => "invalid_expression",
        }
    }
}
