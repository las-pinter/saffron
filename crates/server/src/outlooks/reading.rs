//! The model's answer to an outlook prompt, read strictly so a stray shape
//! cannot be stored.

use serde::Deserialize;

/// The most risks an outlook may name.
const MAX_RISKS: usize = 8;

/// One horizon's event probabilities, as the model stated them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Probability {
    /// The horizon, in years.
    pub years: i64,
    /// The chance the return is above zero.
    pub positive: f64,
    /// The chance the instrument beats the benchmark.
    pub beats_benchmark: f64,
    /// The chance it falls twenty percent or more from its start.
    pub falls_20: f64,
}

/// An outlook as the model wrote it, checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// The risks the model named.
    pub risks: Vec<String>,
    /// The bull scenario.
    pub bull: String,
    /// The base scenario.
    pub base: String,
    /// The bear scenario.
    pub bear: String,
    /// The three event probabilities, in horizon order.
    pub horizons: Vec<Probability>,
}

#[derive(Debug, Deserialize)]
struct Raw {
    risks: Vec<String>,
    scenarios: Scenarios,
    probabilities: Vec<RawHorizon>,
}

#[derive(Debug, Deserialize)]
struct Scenarios {
    bull: String,
    base: String,
    bear: String,
}

#[derive(Debug, Deserialize)]
struct RawHorizon {
    years: i64,
    positive: f64,
    beats_benchmark: f64,
    falls_20: f64,
}

/// Reads the object that starts at the first `{` in `text`, or `None` when it
/// is not a valid outlook. Prose around it is ignored; a preamble that carries
/// a brace of its own starts the answer at that brace, so a fenced block reads
/// and a stray brace before it does not.
#[must_use]
pub fn parse(text: &str) -> Option<Reading> {
    let start = text.find('{')?;
    let mut values = serde_json::Deserializer::from_str(&text[start..]).into_iter::<Raw>();
    let raw = values.next()?.ok()?;
    let risks = strings(raw.risks, MAX_RISKS)?;
    let bull = paragraph(&raw.scenarios.bull)?;
    let base = paragraph(&raw.scenarios.base)?;
    let bear = paragraph(&raw.scenarios.bear)?;
    if raw.probabilities.len() != HORIZONS.len() {
        return None;
    }
    let mut horizons = Vec::with_capacity(HORIZONS.len());
    for (raw, years) in raw.probabilities.into_iter().zip(HORIZONS) {
        if raw.years != years {
            return None;
        }
        let probability =
            |value: f64| (value.is_finite() && (0.0..=1.0).contains(&value)).then_some(value);
        horizons.push(Probability {
            years,
            positive: probability(raw.positive)?,
            beats_benchmark: probability(raw.beats_benchmark)?,
            falls_20: probability(raw.falls_20)?,
        });
    }
    Some(Reading {
        risks,
        bull,
        base,
        bear,
        horizons,
    })
}

/// The outlook horizons, in the order the prompt asks for them.
const HORIZONS: [i64; 3] = [1, 3, 5];

/// `items` trimmed and checked: at least one, at most `most`, none blank.
fn strings(items: Vec<String>, most: usize) -> Option<Vec<String>> {
    let items: Vec<String> = items
        .into_iter()
        .map(|item| item.trim().to_owned())
        .collect();
    if items.is_empty() || items.len() > most || items.iter().any(String::is_empty) {
        return None;
    }
    Some(items)
}

/// A scenario trimmed; an empty one is refused.
fn paragraph(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"{
        "risks": ["Rates stay high", "The euro strengthens"],
        "scenarios": {"bull": "Orders grow.", "base": "Flat.", "bear": "Margins fall."},
        "probabilities": [
            {"years": 1, "positive": 0.62, "beats_benchmark": 0.55, "falls_20": 0.18},
            {"years": 3, "positive": 0.66, "beats_benchmark": 0.5, "falls_20": 0.3},
            {"years": 5, "positive": 0.7, "beats_benchmark": 0.52, "falls_20": 0.4}
        ]
    }"#;

    #[test]
    fn an_outlook_is_read_from_the_answer() {
        let reading = parse(GOOD).expect("a valid outlook");

        assert_eq!(reading.risks, ["Rates stay high", "The euro strengthens"]);
        assert_eq!(reading.base, "Flat.");
        assert_eq!(reading.horizons.len(), 3);
        assert_eq!(reading.horizons[0].years, 1);
        assert!((reading.horizons[2].falls_20 - 0.4).abs() < f64::EPSILON);
    }

    #[test]
    fn a_fenced_answer_is_read() {
        let text = format!("Here it is:\n```json\n{GOOD}\n```");

        assert!(parse(&text).is_some());
    }

    #[test]
    fn a_probability_outside_zero_to_one_is_dropped() {
        let text = GOOD.replace("\"positive\": 0.62", "\"positive\": 1.2");

        assert_eq!(parse(&text), None);
    }

    #[test]
    fn a_horizon_out_of_order_is_dropped() {
        let text = GOOD.replace("\"years\": 1", "\"years\": 2");

        assert_eq!(parse(&text), None);
    }

    #[test]
    fn a_missing_horizon_is_dropped() {
        let text = GOOD.replace(
            ",\n            {\"years\": 5, \"positive\": 0.7, \"beats_benchmark\": 0.52, \"falls_20\": 0.4}",
            "",
        );
        assert_ne!(text, GOOD, "the fixture lost a horizon");

        assert_eq!(parse(&text), None);
    }

    #[test]
    fn an_outlook_without_risks_is_dropped() {
        let text = GOOD.replace(r#"["Rates stay high", "The euro strengthens"]"#, "[]");

        assert_eq!(parse(&text), None);
    }

    #[test]
    fn more_than_eight_risks_are_dropped() {
        let eight: Vec<String> = (1..=8).map(|n| format!("\"Risk {n}\"")).collect();
        let nine: Vec<String> = (1..=9).map(|n| format!("\"Risk {n}\"")).collect();
        let at_eight = GOOD.replace(
            r#"["Rates stay high", "The euro strengthens"]"#,
            &format!("[{}]", eight.join(", ")),
        );
        let at_nine = GOOD.replace(
            r#"["Rates stay high", "The euro strengthens"]"#,
            &format!("[{}]", nine.join(", ")),
        );

        assert!(parse(&at_eight).is_some());
        assert_eq!(parse(&at_nine), None);
    }

    #[test]
    fn an_empty_scenario_is_dropped() {
        let text = GOOD.replace("\"bear\": \"Margins fall.\"", "\"bear\": \"  \"");

        assert_eq!(parse(&text), None);
    }
}
