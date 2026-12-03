//! The Google News XML: one item's fields, the unsupported-markup handling, and
//! the title and summary clean-up. A reference such as `&amp;` arrives as its own
//! event, so the text is not trimmed per event; the fields are trimmed once the
//! item is complete.

use jiff::Timestamp;
use quick_xml::{Reader, events::Event};

/// How long the stored description may be.
const SUMMARY_CHARS: usize = 500;

/// One `<item>` as the feed wrote it.
#[derive(Debug, Default)]
pub(crate) struct RawItem {
    pub(crate) title: String,
    pub(crate) link: String,
    pub(crate) guid: Option<String>,
    pub(crate) published: Option<String>,
    pub(crate) source: Option<String>,
    pub(crate) description: Option<String>,
}

/// The headline without the ` - Publisher` suffix Google appends.
pub(crate) fn clean_title(title: &str, source: Option<&str>) -> Option<String> {
    let mut title = title.trim();
    if let Some(source) = source.map(str::trim).filter(|source| !source.is_empty()) {
        for separator in [" - ", " – ", " — "] {
            if let Some(stripped) = title.strip_suffix(&format!("{separator}{source}")) {
                title = stripped.trim();
                break;
            }
        }
    }
    (!title.is_empty()).then(|| title.to_owned())
}

/// The description as one plain line of text, cut to [`SUMMARY_CHARS`].
pub(crate) fn summary(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut in_tag = false;
    for character in html.chars() {
        match character {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                text.push(' ');
            }
            _ if !in_tag => text.push(character),
            _ => {}
        }
    }
    let text = text
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match collapsed.char_indices().nth(SUMMARY_CHARS) {
        Some((end, _)) => collapsed[..end].trim_end().to_owned(),
        None => collapsed,
    }
}

/// The feed's RFC 2822 `pubDate` as a timestamp.
pub(crate) fn parse_published(text: &str) -> Option<Timestamp> {
    jiff::fmt::rfc2822::parse(text.trim())
        .ok()
        .map(|zoned| zoned.timestamp())
}

/// The `<item>` elements of an RSS feed.
///
/// The text is not trimmed per event: a reference such as `&amp;` splits the text
/// into separate events, and trimming each side would lose the spaces around it.
/// Each field is trimmed once the item is complete.
pub(crate) fn parse(xml: &str) -> Result<Vec<RawItem>, quick_xml::Error> {
    let mut reader = Reader::from_str(xml);
    let mut items = Vec::new();
    let mut current: Option<RawItem> = None;
    let mut field: Option<&'static str> = None;
    loop {
        match reader.read_event()? {
            Event::Start(event) => match event.name().as_ref() {
                "item" => current = Some(RawItem::default()),
                "title" => field = Some("title"),
                "link" => field = Some("link"),
                "guid" => field = Some("guid"),
                "pubDate" => field = Some("published"),
                "source" => field = Some("source"),
                "description" => field = Some("description"),
                _ => {}
            },
            Event::End(event) => {
                if event.name().as_ref() == "item"
                    && let Some(item) = current.take()
                {
                    items.push(item.trimmed());
                }
                if matches!(
                    event.name().as_ref(),
                    "title" | "link" | "guid" | "pubDate" | "source" | "description"
                ) {
                    field = None;
                }
            }
            Event::Text(text) => {
                if let (Some(item), Some(field)) = (current.as_mut(), field) {
                    assign(item, field, &text.xml10_content());
                }
            }
            Event::CData(text) => {
                if let (Some(item), Some(field)) = (current.as_mut(), field) {
                    assign(item, field, &text);
                }
            }
            // A reference arrives as its own event; dropping it would run the
            // words on either side together.
            Event::GeneralRef(reference) => {
                if let (Some(item), Some(field)) = (current.as_mut(), field) {
                    resolve(item, field, &reference);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(items)
}

impl RawItem {
    /// The fields with the surrounding whitespace cut off; an optional field
    /// left empty is absent rather than stored as an empty string.
    fn trimmed(mut self) -> Self {
        self.title = self.title.trim().to_owned();
        self.link = self.link.trim().to_owned();
        self.guid = trimmed_optional(self.guid);
        self.published = trimmed_optional(self.published);
        self.source = trimmed_optional(self.source);
        self.description = trimmed_optional(self.description);
        self
    }
}

/// `value` without its surrounding whitespace, or `None` when nothing is left.
fn trimmed_optional(value: Option<String>) -> Option<String> {
    value.and_then(|value| {
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_owned())
    })
}

/// Puts the character behind a reference into the item's field.
fn resolve(item: &mut RawItem, field: &str, reference: &quick_xml::events::BytesRef<'_>) {
    if let Ok(Some(character)) = reference.resolve_char_ref() {
        assign(item, field, &character.to_string());
        return;
    }
    let resolved = match reference.as_ref() {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        _ => return,
    };
    assign(item, field, resolved);
}

/// Puts one text fragment into the item's field.
fn assign(item: &mut RawItem, field: &str, text: &str) {
    // Whitespace between two references is part of the words around them, so it
    // is kept; the field is trimmed once the item is complete.
    match field {
        "title" => item.title.push_str(text),
        "link" => item.link.push_str(text),
        "guid" => item.guid.get_or_insert_with(String::new).push_str(text),
        "published" => item
            .published
            .get_or_insert_with(String::new)
            .push_str(text),
        "source" => item.source.get_or_insert_with(String::new).push_str(text),
        "description" => item
            .description
            .get_or_insert_with(String::new)
            .push_str(text),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = r#"<?xml version="1.0"?>
<rss version="2.0"><channel><title>"Nokia Oyj"</title>
<item><title>Nokia wins a deal - Reuters</title>
<link>https://news.google.com/rss/articles/CBMi1</link>
<guid>CBMi1</guid><pubDate>Sun, 29 Nov 2026 09:47:07 GMT</pubDate>
<source url="https://reuters.com">Reuters</source>
<description><![CDATA[<a href="x">Nokia wins</a>&nbsp;&amp; more]]></description></item>
</channel></rss>"#;

    #[test]
    fn one_item_yields_its_fields() {
        let items = parse(FEED).expect("parse");
        assert_eq!(items.len(), 1);
        let item = &items[0];
        assert_eq!(item.title, "Nokia wins a deal - Reuters");
        assert_eq!(item.source.as_deref(), Some("Reuters"));
        assert_eq!(item.guid.as_deref(), Some("CBMi1"));
    }

    #[test]
    fn a_reference_keeps_its_character_and_its_spaces() {
        let xml = r"<rss><channel>
<item><title>AT&amp;T and Nokia</title>
<link>https://example.test/a?x=1&amp;y=2</link><guid>g5</guid>
<pubDate>Wed, 25 Nov 2026 09:00:00 GMT</pubDate>
<description>Nokia &amp; Ericsson &lt;b&gt;deal&lt;/b&gt;</description></item>
</channel></rss>";
        let items = parse(xml).expect("parse");

        assert_eq!(items.len(), 1);
        let item = &items[0];
        assert_eq!(item.title, "AT&T and Nokia");
        assert_eq!(item.link, "https://example.test/a?x=1&y=2");
        assert_eq!(
            summary(item.description.as_deref().expect("the description")),
            "Nokia & Ericsson deal"
        );
    }

    #[test]
    fn the_publisher_suffix_is_stripped() {
        assert_eq!(
            clean_title("Nokia wins a deal - Reuters", Some("Reuters")).as_deref(),
            Some("Nokia wins a deal")
        );
    }

    #[test]
    fn the_description_becomes_plain_text() {
        assert_eq!(
            summary("<a href=\"x\">Nokia wins</a>&nbsp;&amp; more"),
            "Nokia wins & more"
        );
    }

    #[test]
    fn a_space_between_two_references_survives() {
        let xml = r"<rss><channel>
<item><title>A&amp; &#34;B&#34;</title>
<link>https://example.test/a</link><guid>g6</guid>
<pubDate>Wed, 25 Nov 2026 09:00:00 GMT</pubDate>
<description>deal</description></item>
</channel></rss>";
        let items = parse(xml).expect("parse");

        assert_eq!(items[0].title, "A& \"B\"");
    }

    #[test]
    fn an_empty_optional_field_is_absent() {
        let xml = r"<rss><channel>
<item><title>Nokia wins a deal</title>
<link>https://example.test/a</link><guid>  </guid>
<pubDate>Wed, 25 Nov 2026 09:00:00 GMT</pubDate>
<source></source><description> </description></item>
</channel></rss>";
        let items = parse(xml).expect("parse");

        let item = &items[0];
        assert_eq!(item.guid, None);
        assert_eq!(item.source, None);
        assert_eq!(item.description, None);
    }
}
