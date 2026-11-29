//! The portfolio block a prompt carries, in real or in privacy form.

use std::fmt::Write;

use rust_decimal::Decimal;

/// One holding as a prompt shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldingLine {
    /// The instrument's name.
    pub name: String,
    /// Its value in EUR.
    pub value: Decimal,
    /// Its share of the portfolio in percent.
    pub weight: Decimal,
}

/// The holdings block: names and weights, with the EUR values unless `privacy`
/// is on, so that a private prompt carries no absolute amount.
#[must_use]
pub fn portfolio_summary(lines: &[HoldingLine], privacy: bool) -> String {
    let mut text = String::new();
    for line in lines {
        if privacy {
            let _ = writeln!(
                text,
                "- {}: {:.1}% of the portfolio",
                line.name, line.weight
            );
        } else {
            let _ = writeln!(
                text,
                "- {}: {:.2} EUR ({:.1}% of the portfolio)",
                line.name, line.value, line.weight
            );
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;

    fn lines() -> Vec<HoldingLine> {
        vec![HoldingLine {
            name: "Nokia".to_owned(),
            value: Decimal::from_str("1234.56").expect("decimal"),
            weight: Decimal::from_str("12.3").expect("decimal"),
        }]
    }

    #[test]
    fn a_normal_prompt_carries_the_value() {
        let text = portfolio_summary(&lines(), false);

        assert!(text.contains("1234.56 EUR"), "{text}");
        assert!(text.contains("12.3%"), "{text}");
    }

    #[test]
    fn a_private_prompt_carries_no_euro_amount() {
        let text = portfolio_summary(&lines(), true);

        assert!(!text.contains("EUR"), "{text}");
        assert!(!text.contains('€'), "{text}");
        assert!(!text.contains("1234"), "{text}");
        assert!(text.contains("12.3%"), "{text}");
    }
}
