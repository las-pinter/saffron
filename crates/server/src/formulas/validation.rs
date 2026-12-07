//! The checks a formula passes before it is stored.

use saffron_core::formula::{Formula as Expression, Scope};

use crate::error::{ApiError, ApiResult};

/// The longest formula name, in characters.
pub const MAX_NAME_CHARS: usize = 80;
/// The longest formula description, in characters.
pub const MAX_DESCRIPTION_CHARS: usize = 500;
/// The most formulas one portfolio holds.
pub const MAX_FORMULAS: i64 = 50;

/// Trims and checks a formula name.
pub fn check_name(raw: &str) -> ApiResult<String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(ApiError::bad_request(
            "invalid_name",
            "a formula needs a name",
        ));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(ApiError::bad_request(
            "invalid_name",
            format!("a formula name is at most {MAX_NAME_CHARS} characters"),
        ));
    }
    Ok(name.to_owned())
}

/// Checks a formula description.
pub fn check_description(raw: &str) -> ApiResult<String> {
    if raw.chars().count() > MAX_DESCRIPTION_CHARS {
        return Err(ApiError::bad_request(
            "invalid_description",
            format!("a formula description is at most {MAX_DESCRIPTION_CHARS} characters"),
        ));
    }
    Ok(raw.to_owned())
}

/// Parses and type-checks `expression` for `scope`.
pub fn check_expression(scope: Scope, expression: &str) -> ApiResult<Expression> {
    Expression::parse(scope, expression)
        .map_err(|error| ApiError::bad_request(error.code(), error.to_string()))
}

/// The refusal of a formula with neither a metric nor an alert.
pub fn nothing_enabled() -> ApiError {
    ApiError::bad_request(
        "nothing_enabled",
        "a formula is shown as a metric, watched as an alert, or both",
    )
}
