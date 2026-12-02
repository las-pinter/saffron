//! General news from Google News RSS.
//!
//! One query per held instrument, by the quoted issuer name: the feed is scoped to
//! the instrument, and the title is checked for the alias before linking. The
//! feed asks for personal, non-commercial use, so the requests are spaced out and
//! only the headline, a short text description, and the link are kept.

use std::time::Duration;

use axum::http::StatusCode;
use saffron_db::{
    news::{self, NewItem},
    time,
};

use crate::{
    error::{ApiError, ApiResult},
    state::AppState,
};

use super::{HeldInstrument, Outcome, mapping};
use parse::{clean_title, parse, parse_published, summary};

mod parse;

/// The value of `news.source` for these items.
pub const SOURCE: &str = "google";
/// The pause between two instrument queries, to keep the feed use gentle.
pub const PAUSE: Duration = Duration::from_secs(1);
/// Title fragments of Google's quote pages, which are not news.
const STATIC_PAGES: &[&str] = &["stock forecast", "seasonal returns", "options chain"];

/// Fetches the feed of every held instrument, one query at a time.
pub async fn fetch(state: &AppState, held: &[HeldInstrument]) -> ApiResult<Outcome> {
    let http = super::http()?;
    let mut outcome = Outcome {
        stored: 0,
        ok: true,
        truncated: false,
    };
    for (index, instrument) in held.iter().enumerate() {
        if index > 0 {
            tokio::time::sleep(PAUSE).await;
        }
        match fetch_one(state, &http, instrument).await {
            Ok(count) => outcome.stored += count,
            Err(error) => {
                outcome.ok = false;
                tracing::warn!(%error, instrument = instrument.id, "the Google news fetch failed");
            }
        }
    }
    Ok(outcome)
}

async fn fetch_one(
    state: &AppState,
    http: &reqwest::Client,
    instrument: &HeldInstrument,
) -> ApiResult<usize> {
    let query = query_text(&instrument.name);
    let response = http
        .get(state.news.google.clone())
        .query(&[
            ("q", query.as_str()),
            ("hl", "en-US"),
            ("gl", "US"),
            ("ceid", "US:en"),
        ])
        .send()
        .await
        .map_err(|error| {
            ApiError::new(
                StatusCode::BAD_GATEWAY,
                "news_unavailable",
                format!("the Google news feed could not be reached: {error}"),
            )
        })?;
    if !response.status().is_success() {
        return Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "news_unavailable",
            format!("the Google news feed answered {}", response.status()),
        ));
    }
    let xml = response.text().await.map_err(|error| {
        ApiError::new(
            StatusCode::BAD_GATEWAY,
            "news_unavailable",
            format!("the Google news feed could not be read: {error}"),
        )
    })?;
    let items = parse(&xml).map_err(|error| {
        ApiError::new(
            StatusCode::BAD_GATEWAY,
            "news_unavailable",
            format!("the Google news feed is not RSS: {error}"),
        )
    })?;
    let alias = mapping::canonical(&instrument.name);
    let seen_at = time::to_text(state.clock.now());
    let mut stored = 0;
    for raw in items {
        let Some(published) = raw.published.as_deref().and_then(parse_published) else {
            continue;
        };
        let Some(title) = clean_title(&raw.title, raw.source.as_deref()) else {
            continue;
        };
        // The query scopes the feed; the title must still name the issuer, and a
        // quote page is not a story.
        if !mentions(&alias, &title) || is_static_page(&title) {
            continue;
        }
        let Some(link) = (!raw.link.is_empty()).then(|| raw.link.clone()) else {
            continue;
        };
        let new = NewItem {
            source: SOURCE.to_owned(),
            source_id: raw.guid.clone(),
            url: link,
            title,
            summary: raw.description.as_deref().map(summary),
            category: None,
            publisher: raw.source.clone(),
            published_at: time::to_text(published),
            published_day: published
                .to_zoned_datetime(state.timezone.clone())
                .date()
                .to_string(),
        };
        let (id, created) = news::store(&state.pool, &new, &seen_at).await?;
        news::link(&state.pool, id, instrument.id).await?;
        if created {
            stored += 1;
        }
    }
    Ok(stored)
}

/// The feed query for a name: an exact phrase, which keeps brand stories out.
/// A quote inside the name would close the phrase early, so it becomes a space.
fn query_text(name: &str) -> String {
    let name = name.trim().replace('"', " ");
    format!(
        "\"{}\"",
        name.split_whitespace().collect::<Vec<_>>().join(" ")
    )
}

/// Whether `title` is one of Google's quote pages rather than a story.
fn is_static_page(title: &str) -> bool {
    let title = title.to_lowercase();
    STATIC_PAGES.iter().any(|fragment| title.contains(fragment))
}

/// Whether `title` carries the alias as consecutive whole tokens.
fn mentions(alias: &[String], title: &str) -> bool {
    let words = mapping::tokens(title);
    !alias.is_empty() && words.windows(alias.len()).any(|window| window == alias)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_query_asks_for_the_exact_name() {
        assert_eq!(query_text("Nokia Oyj"), "\"Nokia Oyj\"");
        // A quote in the name would close the phrase early.
        assert_eq!(query_text("Nokia \"Oyj\""), "\"Nokia Oyj\"");
    }

    #[test]
    fn a_static_quote_page_is_skipped() {
        assert!(is_static_page("Nokia Oyj Stock Forecasts"));
        assert!(is_static_page("Nokia Oyj - Seasonal returns chart"));
        assert!(!is_static_page("Nokia wins an AI network deal"));
    }

    #[test]
    fn only_a_whole_alias_links() {
        assert!(mentions(&mapping::canonical("Nokia"), "Nokia wins a deal"));
        assert!(!mentions(
            &mapping::canonical("Nokia"),
            "Nokian Tyres raises its outlook"
        ));
    }
}
