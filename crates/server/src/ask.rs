//! The ask box: one question about one portfolio, answered through the
//! read-only grounding tools in a bounded loop.

use axum::{Json, Router, extract::State, routing::post};
use saffron_ai::{ChatRequest, Message, ToolCall};
use saffron_db::audit;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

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
/// How many rounds of tool calls the model may make.
const ROUNDS: usize = 3;
/// How many tool calls one question may spend.
const TOOL_CALLS: usize = 6;
/// How many web searches one question may spend.
const SEARCHES: usize = 3;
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
    /// Whether this question may use the web search, the provider's or Exa's.
    #[serde(default)]
    pub search: bool,
}

/// One answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskView {
    /// The answer text.
    pub answer: String,
    /// The tools the model asked for, in order.
    pub tools: Vec<String>,
    /// The pages a web search used.
    pub sources: Vec<String>,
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
    let ways = search_ways(&state, session.user.id, body.search).await?;
    let portfolio = &access.0.portfolio;
    let lines = crate::positions::sorted_holding_lines(&state, portfolio).await?;
    let mut messages = vec![Message::user(saffron_ai::ask::ask_message(
        &question,
        &lines,
        &portfolio.base_currency,
        portfolio.id,
    ))];
    let tools = crate::tools::definitions_with(ways.exa);
    let max_tokens = ai::reply_budget(&state, ai::Job::Ask).await?;
    // One id for the whole question, so every tool round shares one session.
    let conversation = Uuid::new_v4().simple().to_string();
    let mut used: Vec<String> = Vec::new();
    let mut searches: usize = 0;
    let mut sources: Vec<String> = Vec::new();
    for round in 0..ROUNDS {
        let reply = complete(
            &state,
            AiCall {
                user_id: Some(session.user.id),
                purpose: PURPOSE,
                request: ChatRequest {
                    system: Some(saffron_ai::ask::ASK_SYSTEM.to_owned()),
                    session: Some(conversation.clone()),
                    messages: messages.clone(),
                    tools: tools.clone(),
                    max_tokens,
                    // One searched turn per question: a later turn cannot carry the
                    // search blocks back, and a second search would cost again.
                    web_search: ways.native && round == 0,
                },
            },
        )
        .await?;
        gather(&mut sources, &reply.sources);
        if reply.tool_calls.is_empty() {
            let reply = saffron_ai::ChatResponse { sources, ..reply };
            return finish(&state, session.user.id, portfolio, &used, reply).await;
        }
        messages.push(Message {
            role: saffron_ai::Role::Assistant,
            content: reply.text,
            tool_calls: reply.tool_calls.clone(),
            tool_call_id: None,
            tool_error: false,
        });
        for call in reply.tool_calls {
            let (result, failed) = tool_result(
                &state,
                session.user.id,
                portfolio.id,
                &call,
                &mut used,
                &mut searches,
                &mut sources,
            )
            .await;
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
    let system = closing_system();
    let reply = complete(
        &state,
        AiCall {
            user_id: Some(session.user.id),
            purpose: PURPOSE,
            request: ChatRequest {
                system: Some(system),
                session: Some(conversation),
                messages,
                tools: Vec::new(),
                max_tokens,
                web_search: false,
            },
        },
    )
    .await?;
    gather(&mut sources, &reply.sources);
    let reply = saffron_ai::ChatResponse { sources, ..reply };
    finish(&state, session.user.id, portfolio, &used, reply).await
}

/// The system prompt of the closing turn, which asks for no more tools.
fn closing_system() -> String {
    format!(
        "{}\n\nAnswer now with the facts you have; do not ask for more tools.",
        saffron_ai::ask::ASK_SYSTEM
    )
}

/// How a question may search.
#[derive(Debug, Clone, Copy)]
struct SearchWays {
    /// The provider's own web search is available.
    native: bool,
    /// Exa answers through the tool loop.
    exa: bool,
}

/// Whether `asked` may search, and how. A switch that is off refuses the ask;
/// a switch that is on with nothing to search with is refused too.
async fn search_ways(state: &AppState, user_id: i64, asked: bool) -> ApiResult<SearchWays> {
    let enabled = asked && ai::web_search(state, user_id).await?;
    if asked && !enabled {
        return Err(ApiError::forbidden(
            "search_not_enabled",
            "turn on web search under Settings to use it",
        ));
    }
    if !enabled {
        return Ok(SearchWays {
            native: false,
            exa: false,
        });
    }
    let Some(config) = ai::config(state).await? else {
        return Err(ApiError::bad_request(
            "ai_not_configured",
            "set an AI provider under Settings first",
        ));
    };
    let native = ai::search_capable(&config);
    let exa = crate::search::settings::key(state).await?.is_some();
    if !native && !exa {
        return Err(ApiError::bad_request(
            "search_unavailable",
            "this provider has no web search and no Exa key is set; add one under Settings",
        ));
    }
    Ok(SearchWays { native, exa })
}

/// Adds the pages `found` to `sources`, each once, in order.
fn gather(sources: &mut Vec<String>, found: &[String]) {
    for url in found {
        saffron_ai::push_once(sources, url);
    }
}

/// Adds the URLs of one search answer to `sources`, each once.
fn gather_search(sources: &mut Vec<String>, data: &serde_json::Value) {
    for hit in data.as_array().into_iter().flatten() {
        if let Some(url) = hit.get("url").and_then(serde_json::Value::as_str) {
            saffron_ai::push_once(sources, url);
        }
    }
}

/// Runs one tool call, or reports the refusal back to the model; the call count
/// covers the whole question, and a failure is flagged so the provider sees it.
async fn tool_result(
    state: &AppState,
    user_id: i64,
    portfolio_id: i64,
    call: &ToolCall,
    used: &mut Vec<String>,
    searches: &mut usize,
    sources: &mut Vec<String>,
) -> (String, bool) {
    if used.len() >= TOOL_CALLS {
        return (
            "{\"error\": \"the tool budget is spent; answer with what you have\"}".to_owned(),
            true,
        );
    }
    if call.name == "web_search" && *searches >= SEARCHES {
        return (
            "{\"error\": \"the search budget is spent; answer with what you have\"}".to_owned(),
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
    if call.name == "web_search" {
        *searches += 1;
    }
    used.push(call.name.clone());
    match crate::tools::call(
        state,
        user_id,
        &call.name,
        &call.arguments,
        crate::tools::Scope::Ai,
    )
    .await
    {
        Ok(answer) => {
            if call.name == "web_search" {
                gather_search(sources, &answer.data);
            }
            (
                serde_json::to_string(&answer)
                    .unwrap_or_else(|_| "{\"error\": \"the answer could not be read\"}".to_owned()),
                false,
            )
        }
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
    reply: saffron_ai::ChatResponse,
) -> ApiResult<Json<AskView>> {
    let answer = reply.text.trim();
    if answer.is_empty() {
        return Err(ApiError::new(
            axum::http::StatusCode::BAD_GATEWAY,
            "ai_invalid_reply",
            "the model gave no answer",
        ));
    }
    let detail = serde_json::json!({ "tools": used, "sources": reply.sources }).to_string();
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
        sources: reply.sources,
    }))
}
