//! The parts of the tool loop the AI features share: one tool call, and the
//! closing turn that asks for no more.

use saffron_ai::ToolCall;
use serde_json::json;

use crate::{error::ApiResult, state::AppState};

/// Runs one tool call for an AI feature; a search answer's URLs join
/// `sources`. Answers the text the model sees and whether the call failed.
pub async fn run_tool(
    state: &AppState,
    user_id: Option<i64>,
    call: &ToolCall,
    sources: &mut Vec<String>,
) -> (String, bool) {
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
