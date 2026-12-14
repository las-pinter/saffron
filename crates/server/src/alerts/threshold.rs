//! What a rule's threshold may be, and what a missing one means.

use rust_decimal::Decimal;
use saffron_db::decimal;

use crate::error::{ApiError, ApiResult};

use super::{DEFAULT_IMPACT, RuleKind};

/// Checks a threshold for `kind` and returns it as stored text.
pub(super) fn check_threshold(kind: RuleKind, text: Option<&str>) -> ApiResult<Option<String>> {
    if !kind.has_threshold() {
        return if text.is_none() {
            Ok(None)
        } else {
            Err(ApiError::bad_request(
                "threshold_not_allowed",
                "this rule takes no threshold",
            ))
        };
    }
    let Some(text) = text else {
        return default_impact(kind);
    };
    // The rule editor may send the field back blank; a news-impact rule then
    // takes its default impact.
    if text.trim().is_empty() && kind == RuleKind::NewsImpact {
        return default_impact(kind);
    }
    let value = decimal::from_text(text.trim()).map_err(|_| {
        ApiError::bad_request("invalid_threshold", "the threshold is not a decimal number")
    })?;
    if value <= Decimal::ZERO {
        return Err(ApiError::bad_request(
            "invalid_threshold",
            "the threshold is greater than zero",
        ));
    }
    if kind == RuleKind::NewsImpact
        && (value < Decimal::ONE || value > Decimal::from(5) || !value.fract().is_zero())
    {
        return Err(ApiError::bad_request(
            "invalid_threshold",
            "a news-impact threshold is a whole number from 1 to 5",
        ));
    }
    if kind == RuleKind::OutlookFall && value >= Decimal::ONE_HUNDRED {
        return Err(ApiError::bad_request(
            "invalid_threshold",
            "an outlook-fall threshold is a chance below 100 percent",
        ));
    }
    Ok(Some(decimal::to_text(value)))
}

/// A news-impact rule's threshold when none was given; every other kind needs
/// one.
fn default_impact(kind: RuleKind) -> ApiResult<Option<String>> {
    if kind == RuleKind::NewsImpact {
        return Ok(Some(DEFAULT_IMPACT.to_string()));
    }
    Err(ApiError::bad_request(
        "threshold_required",
        "this rule needs the number it compares against",
    ))
}
