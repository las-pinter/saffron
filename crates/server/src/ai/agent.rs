//! The parts of the tool loop the AI features share: one tool call, the loop
//! itself, and the closing turn that asks for no more.

use saffron_ai::{ChatRequest, ChatResponse, Message, Role, ToolCall, ToolDef};
use serde_json::json;

use crate::{error::ApiResult, state::AppState};

use super::{Call, complete};

/// One run of the tool loop.
#[derive(Debug)]
pub struct Loop<'a> {
    /// Who asked; `None` for a scheduled job.
    pub user_id: Option<i64>,
    /// What the run is logged under.
    pub purpose: &'a str,
    /// The system prompt.
    pub system: String,
    /// The provider session, when the run keeps one.
    pub session: Option<String>,
    /// The conversation so far.
    pub messages: Vec<Message>,
    /// The tools the model may call; empty skips the loop.
    pub tools: Vec<ToolDef>,
    /// The answer length limit.
    pub max_tokens: u32,
    /// How many searches the run may spend.
    pub searches: usize,
    /// How many tool rounds the run may take.
    pub rounds: usize,
}

/// Runs the loop: tool rounds up to the budget, then one closing answer
/// without tools. Search URLs join the reply's sources.
pub async fn converse(state: &AppState, task: Loop<'_>) -> ApiResult<ChatResponse> {
    let mut messages = task.messages;
    let mut sources: Vec<String> = Vec::new();
    let mut searches = 0;
    if !task.tools.is_empty() {
        for _ in 0..task.rounds {
            let reply = complete(
                state,
                Call {
                    user_id: task.user_id,
                    purpose: task.purpose,
                    request: ChatRequest {
                        system: Some(task.system.clone()),
                        session: task.session.clone(),
                        messages: messages.clone(),
                        tools: task.tools.clone(),
                        max_tokens: task.max_tokens,
                        web_search: false,
                    },
                },
            )
            .await?;
            if reply.tool_calls.is_empty() {
                return Ok(ChatResponse { sources, ..reply });
            }
            messages.push(Message {
                role: Role::Assistant,
                content: reply.text,
                tool_calls: reply.tool_calls.clone(),
                tool_call_id: None,
                tool_error: false,
            });
            for call in reply.tool_calls {
                // A call the job did not offer spends no search from its budget.
                if !task.tools.iter().any(|tool| tool.name == call.name) {
                    let result =
                        json!({ "error": format!("the tool {:?} was not offered", call.name) })
                            .to_string();
                    messages.push(Message::tool_error(call.id, result));
                    continue;
                }
                if searches >= task.searches {
                    messages.push(Message::tool_error(
                        call.id,
                        "the search budget is spent; answer with what you have",
                    ));
                    continue;
                }
                searches += 1;
                let (result, failed) =
                    run_tool(state, task.user_id, &task.tools, &call, &mut sources).await;
                messages.push(if failed {
                    Message::tool_error(call.id, result)
                } else {
                    Message::tool(call.id, result)
                });
            }
            if searches >= task.searches {
                break;
            }
        }
    }
    let reply = complete(
        state,
        Call {
            user_id: task.user_id,
            purpose: task.purpose,
            request: ChatRequest {
                system: Some(closing_system(&task.system)),
                session: task.session,
                messages,
                tools: Vec::new(),
                max_tokens: task.max_tokens,
                web_search: false,
            },
        },
    )
    .await?;
    Ok(ChatResponse { sources, ..reply })
}

/// Runs one offered tool call for an AI feature; a search answer's URLs join
/// `sources`. Answers the text the model sees and whether the call failed. A
/// call the feature did not offer is refused, so a model cannot reach a tool
/// the user switched off.
pub async fn run_tool(
    state: &AppState,
    user_id: Option<i64>,
    allowed: &[ToolDef],
    call: &ToolCall,
    sources: &mut Vec<String>,
) -> (String, bool) {
    if !allowed.iter().any(|tool| tool.name == call.name) {
        return (
            json!({ "error": format!("the tool {:?} was not offered", call.name) }).to_string(),
            true,
        );
    }
    match crate::tools::call_as(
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
        Err(error) => (json!({ "error": error.to_string() }).to_string(), true),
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

/// The system prompt of a closing turn, which asks for no more tools.
#[must_use]
pub fn closing_system(system: &str) -> String {
    format!("{system}\n\nAnswer now with the facts you have; do not ask for more tools.")
}

/// The one tool an unattended job may call.
#[must_use]
pub fn search_tools() -> Vec<saffron_ai::ToolDef> {
    crate::tools::definitions_with(true)
        .into_iter()
        .filter(|tool| tool.name == "web_search")
        .collect()
}

/// Whether an unattended job may search: the admin switch and a key.
pub async fn scheduled_search(state: &AppState) -> ApiResult<bool> {
    Ok(crate::search::settings::scheduled(state).await?
        && crate::search::settings::key(state).await?.is_some())
}
