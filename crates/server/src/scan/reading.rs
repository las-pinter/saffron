//! The model's answer to a scan prompt, read strictly so a stray shape cannot
//! be stored.

use serde::Deserialize;

/// The most events one scan may carry.
const MAX_EVENTS: usize = 8;
/// The most tags one event may carry in each list.
const MAX_TAGS: usize = 3;
/// The longest tag worth storing, so a runaway word cannot break the card.
const MAX_TAG_LEN: usize = 40;

/// One event as the model wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// The headline.
    pub headline: String,
    /// The longer note.
    pub detail: String,
    /// The regions it names.
    pub regions: Vec<String>,
    /// The sectors it names.
    pub sectors: Vec<String>,
    /// The currencies it names.
    pub currencies: Vec<String>,
    /// How grave it is.
    pub severity: String,
}

/// A scan as the model wrote it, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    /// The one-paragraph summary.
    pub summary: String,
    /// Its events, in the order given.
    pub events: Vec<Event>,
}

#[derive(Debug, Deserialize)]
struct Raw {
    summary: String,
    events: Vec<RawEvent>,
}

#[derive(Debug, Deserialize)]
struct RawEvent {
    headline: String,
    detail: String,
    #[serde(default)]
    regions: Vec<String>,
    #[serde(default)]
    sectors: Vec<String>,
    #[serde(default)]
    currencies: Vec<String>,
    severity: String,
}

/// Reads the object that starts at the first `{` in `text`, or `None` when it
/// is not a valid scan. Prose around it is ignored.
#[must_use]
pub fn parse(text: &str) -> Option<Reading> {
    let start = text.find('{')?;
    let mut values = serde_json::Deserializer::from_str(&text[start..]).into_iter::<Raw>();
    let raw = values.next()?.ok()?;
    if raw.events.len() > MAX_EVENTS {
        return None;
    }
    let summary = paragraph(&raw.summary)?;
    let mut events = Vec::with_capacity(raw.events.len());
    for event in raw.events {
        let severity = event.severity.trim().to_lowercase();
        if !matches!(severity.as_str(), "low" | "medium" | "high") {
            return None;
        }
        events.push(Event {
            headline: sentence(&event.headline)?,
            detail: paragraph(&event.detail)?,
            regions: regions(event.regions),
            sectors: tags(event.sectors),
            currencies: tags(event.currencies),
            severity,
        });
    }
    Some(Reading { summary, events })
}

/// A one-line text, trimmed and bounded.
fn sentence(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty() && text.chars().count() <= 200).then(|| text.to_owned())
}

/// A short paragraph, trimmed and bounded.
fn paragraph(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty() && text.chars().count() <= 1_000).then(|| text.to_owned())
}

/// The tags an event names, lowercased, de-duplicated, and bounded.
fn tags(values: Vec<String>) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for value in values {
        let tag = value.trim().to_lowercase().replace(' ', "_");
        if tag.is_empty() || tag.chars().count() > MAX_TAG_LEN || tags.contains(&tag) {
            continue;
        }
        tags.push(tag);
        if tags.len() == MAX_TAGS {
            break;
        }
    }
    tags
}

/// The regions an event names: only the closed list's keys survive, so a region
/// the exposure map can never hold is dropped rather than stored.
fn regions(values: Vec<String>) -> Vec<String> {
    // Filter before the cap, so a valid region after three invalid ones survives.
    let named: Vec<String> = values
        .into_iter()
        .map(|value| value.trim().to_lowercase().replace(' ', "_"))
        .filter(|tag| saffron_core::performance::REGIONS.contains(&tag.as_str()))
        .collect();
    tags(named)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = r#"Here it is:
{"summary": "Rates rise again.", "events": [
  {"headline": "The ECB raises rates", "detail": "A fresh hike.",
   "regions": ["Europe", "europe"], "sectors": ["Financials"],
   "currencies": ["EUR"], "severity": "high"}]}"#;

    #[test]
    fn a_scan_reads_with_its_tags_normalised() {
        let reading = parse(ANSWER).expect("a readable scan");
        assert_eq!(reading.summary, "Rates rise again.");
        assert_eq!(reading.events.len(), 1);
        let event = &reading.events[0];
        assert_eq!(event.regions, vec!["europe".to_owned()]);
        assert_eq!(event.sectors, vec!["financials".to_owned()]);
        assert_eq!(event.currencies, vec!["eur".to_owned()]);
        assert_eq!(event.severity, "high");
    }

    #[test]
    fn an_unknown_severity_is_not_a_scan() {
        let text = ANSWER.replace("\"high\"", "\"severe\"");
        assert!(parse(&text).is_none());
    }

    #[test]
    fn an_empty_summary_is_not_a_scan() {
        let text = ANSWER.replace("\"Rates rise again.\"", "\"  \"");
        assert!(parse(&text).is_none());
    }

    #[test]
    fn a_region_outside_the_closed_list_is_dropped() {
        let text = ANSWER.replace(r#"["Europe", "europe"]"#, r#"["Europe", "mars"]"#);
        let reading = parse(&text).expect("a readable scan");
        assert_eq!(reading.events[0].regions, vec!["europe".to_owned()]);
    }

    #[test]
    fn nine_events_are_not_a_scan() {
        let event = r#"{"headline": "One event", "detail": "A note.",
                        "severity": "low"}"#;
        let events = std::iter::repeat_n(event, 9).collect::<Vec<_>>().join(",");
        let text = format!(r#"{{"summary": "Nine of them.", "events": [{events}]}}"#);
        assert!(parse(&text).is_none());
    }

    #[test]
    fn an_overlong_headline_is_not_a_scan() {
        let text = ANSWER.replace("The ECB raises rates", &"x".repeat(201));
        assert!(parse(&text).is_none());
    }

    #[test]
    fn a_valid_region_after_invalid_ones_survives() {
        let text = ANSWER.replace(
            r#"["Europe", "europe"]"#,
            r#"["mars", "pluto", "venus", "europe"]"#,
        );
        let reading = parse(&text).expect("a readable scan");
        assert_eq!(reading.events[0].regions, vec!["europe".to_owned()]);
    }

    #[test]
    fn an_overlong_tag_is_dropped() {
        let tags = tags(vec!["x".repeat(41), "europe".to_owned()]);
        assert_eq!(tags, vec!["europe"]);
    }

    #[test]
    fn more_than_three_tags_are_cut() {
        let tags = tags(vec![
            "a".to_owned(),
            "b".to_owned(),
            "c".to_owned(),
            "d".to_owned(),
        ]);
        assert_eq!(tags, vec!["a", "b", "c"]);
    }
}
