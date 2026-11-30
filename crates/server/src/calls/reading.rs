//! The model's answer to a call prompt, read strictly so a stray shape cannot
//! be stored.

use saffron_db::{calls::Direction, news_analysis::Confidence};
use serde::Deserialize;

/// The most reasons a call may give.
const MAX_REASONS: usize = 5;
/// The most data items a call may name.
const MAX_DATA_USED: usize = 10;

/// A call as the model wrote it, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    /// Which way the model leans.
    pub direction: Direction,
    /// How sure it is.
    pub confidence: Confidence,
    /// The reasons it gave.
    pub reasons: Vec<String>,
    /// What would prove the call wrong.
    pub invalidation: String,
    /// The data items it says it used.
    pub data_used: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Raw {
    #[serde(rename = "call")]
    call: String,
    confidence: String,
    reasons: Vec<String>,
    invalidation: String,
    data_used: Vec<String>,
}

/// Reads the first JSON object in `text`, or `None` when it is not a valid call.
/// Text around the object is ignored, so a preamble or a trailing note with a
/// brace of its own cannot spoil a usable answer.
#[must_use]
pub fn parse(text: &str) -> Option<Reading> {
    let start = text.find('{')?;
    let mut values = serde_json::Deserializer::from_str(&text[start..]).into_iter::<Raw>();
    let raw = values.next()?.ok()?;
    let direction = Direction::parse(raw.call.trim().to_ascii_lowercase().as_str())?;
    let confidence = Confidence::parse(raw.confidence.trim().to_ascii_lowercase().as_str())?;
    let reasons = strings(raw.reasons, MAX_REASONS)?;
    let data_used = strings(raw.data_used, MAX_DATA_USED)?;
    let invalidation = raw.invalidation.trim().to_owned();
    if invalidation.is_empty() {
        return None;
    }
    Some(Reading {
        direction,
        confidence,
        reasons,
        invalidation,
        data_used,
    })
}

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

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"{"call":"Buy","confidence":"High",
        "reasons":["Beats the benchmark"],"invalidation":"Margins fall",
        "data_used":["prices","news"]}"#;

    #[test]
    fn a_call_is_read_from_the_answer() {
        let reading = parse(GOOD).expect("a valid call");

        assert_eq!(reading.direction, Direction::Buy);
        assert_eq!(reading.confidence, Confidence::High);
        assert_eq!(reading.reasons, ["Beats the benchmark"]);
        assert_eq!(reading.invalidation, "Margins fall");
        assert_eq!(reading.data_used, ["prices", "news"]);
    }

    #[test]
    fn a_fenced_answer_is_read() {
        let text = format!("Here it is:\n```json\n{GOOD}\n```");

        assert!(parse(&text).is_some());
    }

    #[test]
    fn a_trailing_brace_in_prose_is_ignored() {
        let text = format!("{GOOD}\nNote: {{this is prose}}");

        assert!(parse(&text).is_some());
    }

    #[test]
    fn an_unknown_direction_is_dropped() {
        let text = GOOD.replace("\"Buy\"", "\"strong buy\"");

        assert_eq!(parse(&text), None);
    }

    #[test]
    fn a_call_without_reasons_is_dropped() {
        let text = GOOD.replace(r#"["Beats the benchmark"]"#, "[]");

        assert_eq!(parse(&text), None);
    }

    #[test]
    fn a_call_without_an_invalidation_is_dropped() {
        let text = GOOD.replace("Margins fall", "  ");

        assert_eq!(parse(&text), None);
    }

    #[test]
    fn a_call_with_too_many_reasons_is_dropped() {
        let many = (0..=MAX_REASONS)
            .map(|index| format!("\"reason {index}\""))
            .collect::<Vec<_>>()
            .join(",");
        let text = GOOD.replace(r#"["Beats the benchmark"]"#, &format!("[{many}]"));

        assert_eq!(parse(&text), None);
    }
}
