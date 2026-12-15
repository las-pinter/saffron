//! Writing one weekly review: the facts, the AI note, the store, and the push.

use std::fmt::Write;

use saffron_ai::{
    ChatRequest, Message,
    review::{REVIEW_SYSTEM, ReviewFacts, review_message},
};
use saffron_db::{portfolios::Portfolio, reviews, time};

use super::facts::{self, Facts, words};
use crate::{error::ApiResult, state::AppState};

/// What a review note is logged under.
pub const PURPOSE: &str = "review";
/// How far back the week's alerts are counted.
const WEEK_HOURS: i64 = 7 * 24;

/// Writes and stores `portfolio`'s review for `week`, the Sunday's date, and
/// pushes it once. Returns `None` when the week's review is already stored, so
/// a retried pass spends nothing twice.
pub(super) async fn run_portfolio(
    state: &AppState,
    portfolio: &Portfolio,
    week: &str,
) -> ApiResult<Option<reviews::Review>> {
    if reviews::exists(&state.pool, portfolio.id, week).await? {
        return Ok(None);
    }
    let earlier = reviews::history(&state.pool, portfolio.id, 1).await?;
    let previous = earlier.first().and_then(|review| {
        serde_json::from_str::<Facts>(&review.facts)
            .inspect_err(|error| {
                tracing::warn!(%error, review = review.id, "an earlier review's facts are unreadable");
            })
            .ok()
            .map(|facts| (review.week.clone(), facts))
    });
    let now = state.clock.now();
    let since = time::to_text(now - jiff::SignedDuration::from_hours(WEEK_HOURS));
    let facts = facts::gather(
        state,
        portfolio,
        previous
            .as_ref()
            .map(|(week, facts)| (week.as_str(), facts)),
        &since,
    )
    .await?;
    let note = note(state, portfolio, week, &facts).await;
    let text = serde_json::to_string(&facts).map_err(crate::error::ApiError::internal)?;
    let (note, model) = note.map_or((None, None), |(note, model)| (Some(note), Some(model)));
    let Some(stored) = reviews::insert(
        &state.pool,
        &reviews::Review {
            id: 0,
            portfolio_id: portfolio.id,
            week: week.to_owned(),
            facts: text,
            note,
            model,
            created_at: time::to_text(now),
        },
    )
    .await?
    else {
        return Ok(None);
    };
    crate::notify::push_text(
        state,
        &format!("Saffron: {} weekly review", portfolio.name),
        &push_text(&facts, stored.note.as_deref()),
    )
    .await;
    Ok(Some(stored))
}

/// The AI note and the model that wrote it, or `None` when no provider answered
/// with one. A review is never held back for its note: any failure leaves the
/// figures to stand alone.
async fn note(
    state: &AppState,
    portfolio: &Portfolio,
    week: &str,
    facts: &Facts,
) -> Option<(String, String)> {
    let figures = facts.figure_lines();
    let exposure = facts.exposure_lines();
    let alerts = facts.alert_lines();
    let message = review_message(&ReviewFacts {
        portfolio: &portfolio.name,
        week,
        compared: facts.since.is_some(),
        figures: &figures,
        exposure: &exposure,
        alerts: &alerts,
    });
    let max_tokens = match crate::ai::reply_budget(state, crate::ai::Job::Review).await {
        Ok(tokens) => tokens,
        Err(error) => {
            tracing::warn!(%error, "cannot read the review's reply budget");
            return None;
        }
    };
    let reply = crate::ai::complete(
        state,
        crate::ai::Call {
            user_id: None,
            purpose: PURPOSE,
            request: ChatRequest {
                system: Some(REVIEW_SYSTEM.to_owned()),
                session: None,
                messages: vec![Message::user(message)],
                tools: Vec::new(),
                max_tokens,
                web_search: false,
            },
        },
    )
    .await;
    match reply {
        Ok(reply) if !reply.text.trim().is_empty() => {
            Some((reply.text.trim().to_owned(), reply.model))
        }
        Ok(_) => {
            tracing::warn!(portfolio = portfolio.id, "the model wrote no review note");
            None
        }
        // With no provider the figures-only review is the design; any other
        // failure is a degraded week.
        Err(error) if error.code() == "ai_not_configured" => {
            tracing::info!(
                portfolio = portfolio.id,
                "no AI provider; the review has no note"
            );
            None
        }
        Err(error) => {
            tracing::warn!(%error, portfolio = portfolio.id, "the review stands without a note");
            None
        }
    }
}

/// The push's body: the levels, the figures that turned, the week's alert
/// count, and the note.
fn push_text(facts: &Facts, note: Option<&str>) -> String {
    let (red, amber) = facts.levels();
    let mut text = format!("Risk figures: {red} red, {amber} amber.");
    for figure in facts.turned() {
        let _ = write!(
            text,
            " {} turned {} from {}.",
            words(&figure.key),
            figure.level,
            figure.before_level.as_deref().unwrap_or_default()
        );
    }
    let fired: i64 = facts.alerts.iter().map(|count| count.count).sum();
    let _ = write!(text, " Alerts this week: {fired}.");
    if let Some(note) = note {
        text.push_str("\n\n");
        text.push_str(note);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::facts::{AlertCount, FigureChange};

    fn figure(key: &str, level: &str, before: Option<&str>) -> FigureChange {
        FigureChange {
            key: key.to_owned(),
            unit: "percent".to_owned(),
            value: Some("1".to_owned()),
            level: level.to_owned(),
            before_value: before.map(|_| "1".to_owned()),
            before_level: before.map(str::to_owned),
        }
    }

    #[test]
    fn the_push_names_the_levels_the_turns_the_alerts_and_the_note() {
        let facts = Facts {
            as_of: "2026-11-29".to_owned(),
            since: Some("2026-11-22".to_owned()),
            figures: vec![
                figure("largest_holding", "red", Some("amber")),
                figure("volatility", "amber", Some("amber")),
                figure("drawdown", "green", None),
            ],
            exposure: Vec::new(),
            alerts: vec![
                AlertCount {
                    kind: "risk_level".to_owned(),
                    grade: "watch".to_owned(),
                    count: 1,
                },
                AlertCount {
                    kind: "market_fall".to_owned(),
                    grade: "act".to_owned(),
                    count: 2,
                },
            ],
        };

        assert_eq!(
            push_text(&facts, Some("A busier week.")),
            "Risk figures: 1 red, 1 amber. largest holding turned red from amber. \
             Alerts this week: 3.\n\nA busier week."
        );
        assert_eq!(
            push_text(&facts, None),
            "Risk figures: 1 red, 1 amber. largest holding turned red from amber. \
             Alerts this week: 3."
        );
    }
}
