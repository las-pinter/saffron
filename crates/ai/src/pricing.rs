//! Token prices and the EUR cost of a call.
//!
//! The built-in catalogue holds the providers' list prices converted to EUR per
//! million tokens; an administrator can override any model's prices. A model
//! without a price costs nothing and is marked `price known: false` in the log,
//! which suits a local Ollama model.

use std::{collections::BTreeMap, str::FromStr};

use rust_decimal::Decimal;
use serde::Deserialize;

/// What one provider-run web search costs, in EUR: about USD 10 per 1000 searches.
pub const SEARCH_FEE_EUR: &str = "0.01";

/// The search fee as a decimal. The constant is a literal above, so a value it
/// cannot parse is a build mistake, not a runtime condition.
///
/// # Panics
///
/// Never in release: the constant is a valid decimal, and a test pins it.
#[must_use]
pub fn search_fee() -> Decimal {
    Decimal::from_str(SEARCH_FEE_EUR).expect("the search fee is a decimal")
}

/// A model's price in EUR per million tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Price {
    /// The input price.
    pub input: Decimal,
    /// The output price.
    pub output: Decimal,
}

/// The built-in catalogue: model, input price, output price, in EUR per million
/// tokens at about 0.92 EUR per USD. The Anthropic list prices are $4/$20
/// (Opus 5.5), $2/$10 (Sonnet 5.5), and $0.10/$0.50 (Haiku 5.5); the `OpenAI` rows
/// follow $2/$8 (`gpt-4.1`) and $0.15/$0.60 (`gpt-4o-mini`). An administrator
/// overrides any row.
pub const BUILT_IN: &[(&str, &str, &str)] = &[
    ("claude-opus-5-5", "3.67", "18.33"),
    ("claude-sonnet-5-5", "1.83", "9.17"),
    ("claude-haiku-5-5", "0.09", "0.46"),
    ("gpt-4.1", "1.83", "7.33"),
    ("gpt-4o-mini", "0.14", "0.55"),
];

/// The built-in price of `model`, when the catalogue lists it.
#[must_use]
pub fn built_in(model: &str) -> Option<Price> {
    BUILT_IN
        .iter()
        .find(|(name, _, _)| *name == model)
        .map(|(_, input, output)| Price {
            input: decimal(input),
            output: decimal(output),
        })
}

/// The price of `model`: an override wins over the catalogue.
#[must_use]
pub fn price(model: &str, overrides: &BTreeMap<String, Price>) -> Option<Price> {
    overrides.get(model).copied().or_else(|| built_in(model))
}

/// The EUR cost of one call, to six places.
#[must_use]
pub fn cost(input_tokens: u64, output_tokens: u64, price: Price) -> Decimal {
    let million = Decimal::from(1_000_000_u64);
    let total =
        Decimal::from(input_tokens) * price.input + Decimal::from(output_tokens) * price.output;
    (total / million).round_dp(6)
}

/// Overrides as the settings store them: `{"model": {"input": "1.5", "output": "6"}}`,
/// prices in EUR per million tokens.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PriceText {
    input: String,
    output: String,
}

/// Why the overrides are unusable.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the price overrides are not valid: {0}")]
pub struct PriceError(String);

/// The price overrides in `json`; an empty text means none.
pub fn overrides(json: &str) -> Result<BTreeMap<String, Price>, PriceError> {
    if json.trim().is_empty() {
        return Ok(BTreeMap::new());
    }
    let raw: BTreeMap<String, PriceText> =
        serde_json::from_str(json).map_err(|error| PriceError(error.to_string()))?;
    let mut prices = BTreeMap::new();
    for (model, text) in raw {
        let parse = |field: &str, value: &str| {
            Decimal::from_str(value.trim())
                .ok()
                .filter(|price| !price.is_sign_negative())
                .ok_or_else(|| {
                    PriceError(format!(
                        "{model}: the {field} price is not a positive number"
                    ))
                })
        };
        let price = Price {
            input: parse("input", &text.input)?,
            output: parse("output", &text.output)?,
        };
        prices.insert(model, price);
    }
    Ok(prices)
}

fn decimal(text: &str) -> Decimal {
    Decimal::from_str(text).expect("the catalogue holds decimal prices")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_search_fee_is_a_decimal() {
        assert_eq!(search_fee(), Decimal::new(1, 2));
    }

    #[test]
    fn a_known_model_costs_its_tokens() {
        let price = built_in("claude-sonnet-5-5").expect("priced");

        assert_eq!(cost(1_000_000, 0, price), Decimal::new(183, 2));
        assert_eq!(cost(0, 1_000_000, price), Decimal::new(917, 2));
    }

    #[test]
    fn the_sonnet_row_follows_its_list_price() {
        let sonnet = built_in("claude-sonnet-5-5").expect("priced");
        let opus = built_in("claude-opus-5-5").expect("priced");

        // $2/$10 and $4/$20 per million, converted at about 0.92 EUR per USD.
        assert_eq!(
            sonnet,
            Price {
                input: Decimal::new(183, 2),
                output: Decimal::new(917, 2),
            }
        );
        assert_eq!(
            opus,
            Price {
                input: Decimal::new(367, 2),
                output: Decimal::new(1833, 2),
            }
        );
    }

    #[test]
    fn a_partial_call_rounds_to_six_places() {
        let price = built_in("claude-sonnet-5-5").expect("priced");

        assert_eq!(cost(1_000, 500, price), Decimal::new(6415, 6));
    }

    #[test]
    fn an_override_wins_over_the_catalogue() {
        let overrides = overrides(r#"{"claude-sonnet-5-5": {"input": "1", "output": "2"}}"#)
            .expect("overrides");

        assert_eq!(
            price("claude-sonnet-5-5", &overrides),
            Some(Price {
                input: Decimal::ONE,
                output: Decimal::TWO,
            })
        );
    }

    #[test]
    fn a_broken_override_is_refused() {
        assert!(overrides(r#"{"m": {"input": "x", "output": "2"}}"#).is_err());
        assert!(overrides(r#"{"m": {"input": "-1", "output": "2"}}"#).is_err());
        assert!(overrides("[]").is_err());
    }

    #[test]
    fn an_empty_text_means_no_overrides() {
        assert!(overrides("  ").expect("empty").is_empty());
    }

    #[test]
    fn an_unknown_model_has_no_price() {
        assert_eq!(built_in("llama3"), None);
    }
}
