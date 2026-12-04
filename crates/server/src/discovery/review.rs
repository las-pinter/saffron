//! The AI review: one model call per portfolio per local day, writing a short
//! note on each of the best-fitting candidates.

use std::fmt::Write;

use axum::http::StatusCode;
use saffron_ai::{
    ChatRequest, Message,
    discovery::{Candidate, DISCOVERY_SYSTEM, DiscoveryFacts, discovery_message},
};
use saffron_db::{audit, discovery as store, portfolios::Portfolio, time};
use serde::Deserialize;

use crate::{
    ai::{Call, complete},
    error::{ApiError, ApiResult},
    performance::ShareView,
    state::AppState,
    users::record_audit,
};

use super::view::{self, CandidateView};

/// What a review is logged under in the call log.
pub const PURPOSE: &str = "discovery";
/// The answer length one review may take.
const MAX_TOKENS: u32 = 1200;
/// The longest a stored note may be.
const MAX_NOTE_CHARS: usize = 500;

/// Reviews `portfolio`'s top candidates. A day whose notes are already stored is
/// left alone, so a retry never spends on the same day twice.
pub(crate) async fn run_portfolio(state: &AppState, portfolio: &Portfolio) -> ApiResult<()> {
    // One review at a time: a second run waits rather than spending beside
    // the first.
    let _one_review = state.discovery_runs.lock().await;
    let now = state.clock.now();
    let day = now
        .to_zoned_datetime(state.timezone.clone())
        .date()
        .to_string();
    let stored = store::notes(&state.pool, portfolio.id, &day).await?;
    if !stored.is_empty() {
        return Ok(());
    }
    let discovered = view::discover(state, portfolio).await?;
    let candidates = view::review_candidates(&discovered);
    if candidates.is_empty() {
        return Ok(());
    }
    let facts: Vec<String> = candidates
        .iter()
        .map(|candidate| facts_of(candidate))
        .collect();
    let named: Vec<Candidate<'_>> = candidates
        .iter()
        .zip(&facts)
        .map(|(candidate, facts)| Candidate {
            instrument_id: candidate.instrument_id,
            name: &candidate.name,
            facts,
        })
        .collect();
    let allocation = allocation_text(&discovered.allocation);
    let request = ChatRequest {
        system: Some(DISCOVERY_SYSTEM.to_owned()),
        session: None,
        messages: vec![Message::user(discovery_message(&DiscoveryFacts {
            portfolio: &portfolio.name,
            allocation: &allocation,
            candidates: &named,
        }))],
        tools: Vec::new(),
        max_tokens: MAX_TOKENS,
        web_search: false,
    };
    let reply = complete(
        state,
        Call {
            user_id: None,
            purpose: PURPOSE,
            request,
        },
    )
    .await?;
    let allowed: Vec<i64> = candidates
        .iter()
        .map(|candidate| candidate.instrument_id)
        .collect();
    let notes = parse(&reply.text, &allowed).ok_or_else(|| {
        ApiError::new(
            StatusCode::BAD_GATEWAY,
            "ai_invalid_reply",
            "the model's review could not be read",
        )
    })?;
    store::store_notes(
        &state.pool,
        portfolio.id,
        &day,
        &notes,
        &reply.model,
        &time::to_text(now),
    )
    .await?;
    let detail = serde_json::json!({ "day": day, "notes": notes.len() }).to_string();
    record_audit(
        state,
        audit::Entry {
            user_id: None,
            action: "discovery.review",
            target: Some(&portfolio.name),
            detail: Some(&detail),
        },
    )
    .await;
    Ok(())
}

/// One candidate as the prompt's fact line.
fn facts_of(candidate: &CandidateView) -> String {
    let fee = candidate.fee_percent.as_deref().unwrap_or("unknown");
    format!(
        "6-month return {}%, drawdown {}%, fee {}, fit {}%, class {}",
        candidate.return_6m.as_deref().unwrap_or("?"),
        candidate.drawdown.as_deref().unwrap_or("?"),
        fee,
        candidate.fit_percent.as_deref().unwrap_or("?"),
        candidate.asset_class,
    )
}

/// The allocation as the prompt's block.
fn allocation_text(shares: &[ShareView]) -> String {
    let mut text = String::new();
    for share in shares {
        match &share.target_percent {
            Some(target) => {
                let _ = writeln!(
                    text,
                    "{}: {}% of {}% target",
                    share.key, share.weight_percent, target
                );
            }
            None => {
                let _ = writeln!(text, "{}: {}%", share.key, share.weight_percent);
            }
        }
    }
    text
}

/// The notes in `text`, kept only for an allowed instrument, trimmed, deduped,
/// and capped.
#[must_use]
pub(crate) fn parse(text: &str, allowed: &[i64]) -> Option<Vec<(i64, String)>> {
    let start = text.find('{')?;
    let mut values = serde_json::Deserializer::from_str(&text[start..]).into_iter::<Raw>();
    let raw = values.next()?.ok()?;
    let mut notes: Vec<(i64, String)> = Vec::new();
    for note in raw.notes {
        if !allowed.contains(&note.instrument_id)
            || notes.iter().any(|(id, _)| *id == note.instrument_id)
        {
            continue;
        }
        let text: String = note.note.trim().chars().take(MAX_NOTE_CHARS).collect();
        if text.is_empty() {
            continue;
        }
        notes.push((note.instrument_id, text));
    }
    if notes.is_empty() {
        return None;
    }
    Some(notes)
}

#[derive(Debug, Deserialize)]
struct Raw {
    notes: Vec<RawNote>,
}

#[derive(Debug, Deserialize)]
struct RawNote {
    instrument_id: i64,
    note: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_review_is_read_from_the_answer() {
        let text = r#"{"notes":[{"instrument_id":7,"note":" A cheap world fund. "},
            {"instrument_id":9,"note":"A crowded one."}]}"#;

        let notes = parse(text, &[7, 9]).expect("notes");

        assert_eq!(
            notes,
            [
                (7, "A cheap world fund.".to_owned()),
                (9, "A crowded one.".to_owned())
            ]
        );
    }

    #[test]
    fn a_note_for_an_unknown_instrument_is_dropped() {
        let text = r#"{"notes":[{"instrument_id":7,"note":"Fits."},
            {"instrument_id":42,"note":"Smuggled in."}]}"#;

        let notes = parse(text, &[7]).expect("notes");

        assert_eq!(notes, [(7, "Fits.".to_owned())]);
    }

    #[test]
    fn a_review_offering_only_blank_notes_is_dropped() {
        let text = r#"{"notes":[{"instrument_id":7,"note":"   "}]}"#;

        assert_eq!(parse(text, &[7]), None);
    }

    #[test]
    fn a_long_note_is_cut_to_fit() {
        let long = "x".repeat(MAX_NOTE_CHARS + 100);
        let text = format!(r#"{{"notes":[{{"instrument_id":7,"note":"{long}"}}]}}"#);

        let notes = parse(&text, &[7]).expect("notes");

        assert_eq!(notes[0].1.chars().count(), MAX_NOTE_CHARS);
    }
}
