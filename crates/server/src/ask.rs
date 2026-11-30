//! The ask box: one question about one portfolio, answered through the
//! read-only grounding tools in a bounded loop.

use axum::{Json, Router, extract::State, routing::post};
use saffron_ai::{ChatRequest, Message, ToolCall};
use saffron_db::audit;
use serde::{Deserialize, Serialize};

use crate::{
    ai::{self, Call as AiCall, complete},
    auth::extract::CurrentUser,
    error::{ApiError, ApiResult},
    portfolios::guard::PortfolioAccess,
    request::JsonBody,
    state::AppState,
    users::record_audit,
};

/// What an ask request is logged under.
pub const PURPOSE: &str = "ask";
/// The answer length one ask may take.
const MAX_TOKENS: u32 = 1000;
/// How many rounds of tool calls the model may make.
const ROUNDS: usize = 3;
/// How many tool calls one question may spend.
const TOOL_CALLS: usize = 6;
/// The longest question accepted.
const QUESTION_CHARS: usize = 500;

/// The routes of the ask box, nested at `/portfolios/{portfolio_id}`.
pub fn routes() -> Router<AppState> {
    Router::new().route("/ask", post(ask))
}

/// The body of a question.
#[derive(Debug, Deserialize, Serialize)]
pub struct AskBody {
    /// What the owner asks.
    pub question: String,
}

/// One answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskView {
    /// The answer text.
    pub answer: String,
    /// The tools the model asked for, in order.
    pub tools: Vec<String>,
}

/// `POST /api/portfolios/{portfolio_id}/ask`: answers `question` with the
/// grounding tools, at most [`TOOL_CALLS`] calls deep.
pub async fn ask(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
    JsonBody(body): JsonBody<AskBody>,
) -> ApiResult<Json<AskView>> {
    let question = body.question.trim().to_owned();
    if question.is_empty() || question.chars().count() > QUESTION_CHARS {
        return Err(ApiError::bad_request(
            "invalid_question",
            format!("a question of one to {QUESTION_CHARS} characters is expected"),
        ));
    }
    // Privacy mode keeps amounts out of prompts; tool results would put them
    // back, so the box is refused instead.
    if ai::privacy(&state, session.user.id).await? {
        return Err(ApiError::forbidden(
            "ask_private",
            "privacy mode is on; turn it off to use the ask box",
        ));
    }
    let portfolio = &access.0.portfolio;
    let lines = crate::positions::sorted_holding_lines(&state, portfolio).await?;
    let mut messages = vec![Message::user(saffron_ai::ask::ask_message(
        &question,
        &lines,
        &portfolio.base_currency,
        portfolio.id,
    ))];
    let tools = crate::tools::definitions();
    let mut used: Vec<String> = Vec::new();
    for _ in 0..ROUNDS {
        let reply = complete(
            &state,
            AiCall {
                user_id: Some(session.user.id),
                purpose: PURPOSE,
                request: ChatRequest {
                    system: Some(saffron_ai::ask::ASK_SYSTEM.to_owned()),
                    messages: messages.clone(),
                    tools: tools.clone(),
                    max_tokens: MAX_TOKENS,
                },
            },
        )
        .await?;
        if reply.tool_calls.is_empty() {
            return finish(&state, session.user.id, portfolio, &used, reply.text).await;
        }
        messages.push(Message {
            role: saffron_ai::Role::Assistant,
            content: reply.text,
            tool_calls: reply.tool_calls.clone(),
            tool_call_id: None,
            tool_error: false,
        });
        for call in reply.tool_calls {
            let (result, failed) =
                tool_result(&state, session.user.id, portfolio.id, &call, &mut used).await;
            messages.push(if failed {
                Message::tool_error(call.id, result)
            } else {
                Message::tool(call.id, result)
            });
        }
        // A spent budget has nothing to ask for; go straight to the answer.
        if used.len() >= TOOL_CALLS {
            break;
        }
    }
    // Rounds spent: one last request without tools. The instruction rides in
    // the system prompt, so no user message follows the tool results; Anthropic
    // rejects two user turns in a row.
    let system = format!(
        "{}\n\nAnswer now with the facts you have; do not ask for more tools.",
        saffron_ai::ask::ASK_SYSTEM
    );
    let reply = complete(
        &state,
        AiCall {
            user_id: Some(session.user.id),
            purpose: PURPOSE,
            request: ChatRequest {
                system: Some(system),
                messages,
                tools: Vec::new(),
                max_tokens: MAX_TOKENS,
            },
        },
    )
    .await?;
    finish(&state, session.user.id, portfolio, &used, reply.text).await
}

/// Runs one tool call, or reports the refusal back to the model; the call count
/// covers the whole question, and a failure is flagged so the provider sees it.
async fn tool_result(
    state: &AppState,
    user_id: i64,
    portfolio_id: i64,
    call: &ToolCall,
    used: &mut Vec<String>,
) -> (String, bool) {
    if used.len() >= TOOL_CALLS {
        return (
            "{\"error\": \"the tool budget is spent; answer with what you have\"}".to_owned(),
            true,
        );
    }
    if let Some(other) = call
        .arguments
        .get("portfolio_id")
        .and_then(serde_json::Value::as_i64)
        && other != portfolio_id
    {
        let error = serde_json::json!({
            "error": format!("this question may read only portfolio {portfolio_id}"),
        });
        return (error.to_string(), true);
    }
    used.push(call.name.clone());
    match crate::tools::call(state, user_id, &call.name, &call.arguments).await {
        Ok(answer) => (
            serde_json::to_string(&answer)
                .unwrap_or_else(|_| "{\"error\": \"the answer could not be read\"}".to_owned()),
            false,
        ),
        Err(error) => (
            serde_json::json!({ "error": error.to_string() }).to_string(),
            true,
        ),
    }
}

/// Records the question's tools in the audit log and returns the answer; a
/// blank answer is refused rather than shown as an empty reply.
async fn finish(
    state: &AppState,
    user_id: i64,
    portfolio: &saffron_db::portfolios::Portfolio,
    used: &[String],
    answer: String,
) -> ApiResult<Json<AskView>> {
    let answer = answer.trim();
    if answer.is_empty() {
        return Err(ApiError::new(
            axum::http::StatusCode::BAD_GATEWAY,
            "ai_invalid_reply",
            "the model gave no answer",
        ));
    }
    let detail = serde_json::json!({ "tools": used }).to_string();
    record_audit(
        state,
        audit::Entry {
            user_id: Some(user_id),
            action: "ask.question",
            target: Some(&portfolio.name),
            detail: Some(&detail),
        },
    )
    .await;
    Ok(Json(AskView {
        answer: answer.to_owned(),
        tools: used.to_vec(),
    }))
}
