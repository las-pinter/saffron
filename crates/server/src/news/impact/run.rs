//! One item's read: the prompt, the answer, the stored reading, and its alert.

use std::collections::BTreeMap;

use jiff::SignedDuration;
use saffron_ai::{
    ChatRequest, Message, Role,
    prompt::{self, HoldingLine, NewsReading},
};
use saffron_db::{
    alerts::{Alert, Rule},
    news, news_analysis,
    news_analysis::Analysis,
    portfolios::Portfolio,
    time,
};

use crate::{
    ai::{Call, complete},
    alerts::COOLDOWN_HOURS,
    error::ApiResult,
    state::AppState,
};

use super::{
    MAX_TOKENS, PURPOSE,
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
        messages: vec![Message {
            role: Role::User,
            content: prompt::news_impact_message(
                &reading,
                &named,
                context.privacy,
                &portfolio.base_currency,
            ),
        }],
        max_tokens: MAX_TOKENS,
    };
    let reply = match complete(
        state,
        Call {
            user_id: context.user_id,
            purpose: PURPOSE,
            request,
        },
    )
    .await
    {
        Ok(reply) => reply,
        Err(error) if stops_run(error.code()) => {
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
