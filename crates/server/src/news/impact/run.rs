//! One item's read: the prompt, the answer, the stored reading, and its alert.

use std::collections::BTreeMap;

use jiff::SignedDuration;
use saffron_ai::{
    ChatRequest, Message,
    prompt::{self, HoldingLine, NewsReading},
};
use saffron_db::{
    alerts::{Alert, Rule},
    news, news_analysis,
    news_analysis::Analysis,
    portfolios::Portfolio,
    time,
};

use crate::{alerts::COOLDOWN_HOURS, error::ApiResult, state::AppState};

use super::{
    PURPOSE,
    alert::{alert_for, stored_alert},
    parse,
};

/// What one item did.
#[derive(Default)]
pub(super) struct Step {
    /// Whether its reading was stored.
    pub(super) analyzed: bool,
    /// Whether the provider could not answer and the run should end.
    pub(super) stopped: bool,
    /// The alert it raised, already pushed.
    pub(super) alert: Option<Alert>,
}

/// What one batch of items shares.
pub(super) struct Context<'a> {
    pub(super) state: &'a AppState,
    pub(super) portfolio: &'a Portfolio,
    pub(super) rules: &'a [Rule],
    pub(super) lines: &'a BTreeMap<i64, HoldingLine>,
    pub(super) privacy: bool,
    pub(super) user_id: Option<i64>,
}

/// Reads one item and stores its reading and alert.
pub(super) async fn read_item(
    context: &Context<'_>,
    item: &news::Item,
    linked: &[(i64, String)],
) -> ApiResult<Step> {
    let state = context.state;
    let portfolio = context.portfolio;
    let named: Vec<HoldingLine> = linked
        .iter()
        .filter_map(|(id, _)| context.lines.get(id).cloned())
        .collect();
    let reading = NewsReading {
        title: &item.title,
        summary: item.summary.as_deref(),
        source: &item.source,
        published_at: &item.published_at,
    };
    let request = ChatRequest {
        system: Some(prompt::NEWS_IMPACT_SYSTEM.to_owned()),
        session: None,
        messages: vec![Message::user(prompt::news_impact_message(
            &reading,
            &named,
            context.privacy,
            &portfolio.base_currency,
        ))],
        tools: Vec::new(),
        max_tokens: crate::ai::reply_budget(state, crate::ai::Job::News).await?,
        web_search: false,
    };
    let reply = match crate::ai::converse(
        state,
        crate::ai::Loop {
            user_id: context.user_id,
            purpose: PURPOSE,
            system: request.system.clone().unwrap_or_default(),
            session: request.session.clone(),
            messages: request.messages,
            tools: if crate::ai::scheduled_search(state).await? {
                crate::ai::search_tools()
            } else {
                Vec::new()
            },
            max_tokens: request.max_tokens,
            searches: 1,
            rounds: 1,
        },
    )
    .await
    {
        Ok(reply) => reply,
        Err(error) if stops_run(error.code()) => {
            // A stopped reply is the item's failure to count: a stubborn item
            // is skipped after its attempts instead of blocking the batch for
            // good. A provider-wide failure is not the item's fault.
            if matches!(error.code(), "ai_reply_truncated" | "ai_reasoning_only") {
                note_failed(state, item.id, portfolio.id).await?;
            }
            tracing::warn!(%error, "news impact run stopped");
            return Ok(Step {
                analyzed: false,
                stopped: true,
                alert: None,
            });
        }
        Err(error) => {
            tracing::warn!(news = item.id, %error, "a news reading failed");
            note_failed(state, item.id, portfolio.id).await?;
            return Ok(Step::default());
        }
    };
    let Some(impact) = parse(&reply.text) else {
        tracing::warn!(news = item.id, "a news reading did not parse");
        note_failed(state, item.id, portfolio.id).await?;
        return Ok(Step::default());
    };
    let analysis = Analysis {
        news_id: item.id,
        portfolio_id: portfolio.id,
        model: reply.model,
        summary: impact.summary,
        sentiment: impact.sentiment,
        impact: impact.impact,
        confidence: impact.confidence,
        created_at: time::to_text(state.clock.now()),
    };
    let alert = alert_for(context.rules, portfolio, &item.title, analysis.impact);
    let now = state.clock.now();
    let fired_at = time::to_text(now);
    let since = time::to_text(now - SignedDuration::from_hours(COOLDOWN_HOURS));
    let stored =
        news_analysis::record_with_alert(&state.pool, &analysis, alert.as_ref(), &fired_at, &since)
            .await?;
    let alert = match (stored.alert, alert) {
        (Some(id), Some(alert)) => {
            let alert = stored_alert(id, alert, fired_at);
            // Push now: an error later in the batch must not lose this one.
            crate::notify::deliver(state, &portfolio.name, std::slice::from_ref(&alert)).await;
            Some(alert)
        }
        _ => None,
    };
    Ok(Step {
        analyzed: stored.reading,
        stopped: false,
        alert,
    })
}

/// Whether the error says the provider cannot answer this run at all, so no
/// attempt is charged against the item and nothing later in the batch is tried.
fn stops_run(code: &str) -> bool {
    matches!(
        code,
        "ai_not_configured"
            | "ai_cap_reached"
            | "ai_rate_limited"
            | "ai_unavailable"
            | "ai_refused"
            | "ai_reply_truncated"
            | "ai_reasoning_only"
    )
}

/// Counts one failed try, so the item waits a day and is given up on after
/// [`news_analysis::MAX_ATTEMPTS`] tries.
async fn note_failed(state: &AppState, news_id: i64, portfolio_id: i64) -> ApiResult<()> {
    news_analysis::note_attempt(
        &state.pool,
        news_id,
        portfolio_id,
        &time::to_text(state.clock.now()),
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::stops_run;

    #[test]
    fn a_stopped_reply_stops_the_batch() {
        assert!(stops_run("ai_reply_truncated"));
        assert!(stops_run("ai_reasoning_only"));
        assert!(!stops_run("ai_invalid_reply"));
    }
}
