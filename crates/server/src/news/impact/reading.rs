//! One reading as the model answers it, read out of its text.

use saffron_db::news_analysis::{Confidence, Sentiment};
use serde::Deserialize;

/// One reading as the model answered it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    /// One or two sentences on what the item means.
    pub summary: String,
    /// Which way it points.
    pub sentiment: Sentiment,
    /// How much it changes the outlook, 1 to 5.
    pub impact: i64,
    /// How sure the model is.
    pub confidence: Confidence,
}

/// The answer body as the model writes it.
#[derive(Debug, Deserialize)]
struct Raw {
    summary: String,
    sentiment: String,
    impact: i64,
    confidence: String,
}

/// Reads the JSON object out of an answer, tolerating text around it.
#[must_use]
pub fn parse(text: &str) -> Option<Reading> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    let raw: Raw = serde_json::from_str(text.get(start..=end)?).ok()?;
    // Models sometimes capitalize an enum; the value is the same.
    let sentiment = Sentiment::parse(&raw.sentiment.trim().to_ascii_lowercase())?;
    let confidence = Confidence::parse(&raw.confidence.trim().to_ascii_lowercase())?;
    let summary = raw.summary.trim();
    if summary.is_empty() || !(1..=5).contains(&raw.impact) {
        return None;
    }
    Some(Reading {
        summary: summary.chars().take(500).collect(),
        sentiment,
        impact: raw.impact,
        confidence,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reading_is_read_from_the_answer() {
        let text = "Sure:\n{\"summary\": \"The buyout lifts the shares.\", \
                    \"sentiment\": \"positive\", \"impact\": 5, \"confidence\": \"high\"}\n";
        let reading = parse(text).expect("a reading");

        assert_eq!(reading.impact, 5);
        assert_eq!(reading.sentiment, Sentiment::Positive);
        assert_eq!(reading.confidence, Confidence::High);
        assert_eq!(reading.summary, "The buyout lifts the shares.");
    }

    #[test]
    fn a_capitalized_answer_is_read() {
        let text = "{\"summary\": \"x\", \"sentiment\": \"Positive\", \
                    \"impact\": 4, \"confidence\": \"HIGH\"}";

        let reading = parse(text).expect("a reading");

        assert_eq!(reading.sentiment, Sentiment::Positive);
        assert_eq!(reading.confidence, Confidence::High);
    }

    #[test]
    fn an_out_of_range_impact_is_dropped() {
        let text = "{\"summary\": \"x\", \"sentiment\": \"neutral\", \
                    \"impact\": 9, \"confidence\": \"low\"}";

        assert_eq!(parse(text), None);
    }

    #[test]
    fn a_reading_without_its_fields_is_dropped() {
        assert_eq!(parse("no json here"), None);
        assert_eq!(
            parse(
                "{\"summary\": \"x\", \"sentiment\": \"odd\", \"impact\": 3, \"confidence\": \"low\"}"
            ),
            None
        );
    }
}
