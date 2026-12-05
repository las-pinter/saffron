//! The Anthropic Messages wire format.

use serde::Deserialize;
use serde_json::{Value, json};

use super::super::{AiError, ChatRequest, ChatResponse, Config, Role, ToolCall, Usage};
use crate::push_once;

/// The Anthropic request body; the system prompt travels beside the messages.
pub(crate) fn anthropic_body(config: &Config, request: &ChatRequest) -> Value {
    let mut messages: Vec<Value> = Vec::with_capacity(request.messages.len());
    for message in &request.messages {
        match message.role {
            Role::User => messages.push(json!({ "role": "user", "content": message.content })),
            Role::Assistant => {
                let mut blocks = Vec::new();
                if !message.content.is_empty() {
                    blocks.push(json!({ "type": "text", "text": message.content }));
                }
                for call in &message.tool_calls {
                    blocks.push(json!({
                        "type": "tool_use", "id": call.id,
                        "name": call.name, "input": call.arguments,
                    }));
                }
                messages.push(json!({ "role": "assistant", "content": blocks }));
            }
            Role::Tool => {
                let mut block = json!({
                    "type": "tool_result",
                    "tool_use_id": message.tool_call_id,
                    "content": message.content,
                });
                if message.tool_error {
                    block["is_error"] = json!(true);
                }
                // Every result of one assistant turn belongs in one user message.
                let merged = messages.last().is_some_and(|last| {
                    last["role"] == json!("user") && last["content"].is_array()
                });
                if merged {
                    if let Some(blocks) = messages
                        .last_mut()
                        .and_then(|last| last["content"].as_array_mut())
                    {
                        blocks.push(block);
                    }
                } else {
                    messages.push(json!({ "role": "user", "content": [block] }));
                }
            }
        }
    }
    let mut body = json!({
        "model": config.model,
        "max_tokens": request.max_tokens,
        "messages": messages,
    });
    if let Some(system) = &request.system {
        body["system"] = json!(system);
    }
    let mut tools: Vec<Value> = request
        .tools
        .iter()
        .map(|tool| {
            json!({
                "name": tool.name,
                "description": tool.description,
                "input_schema": tool.input_schema,
            })
        })
        .collect();
    if request.web_search {
        // The provider's own search runs server-side; one use keeps the cost known.
        tools.push(json!({
            "type": "web_search_20260209",
            "name": "web_search",
            "max_uses": 1,
        }));
    }
    if !tools.is_empty() {
        body["tools"] = Value::Array(tools);
    }
    body
}

#[derive(Deserialize)]
struct AnthropicReply {
    #[serde(default)]
    model: Option<String>,
    /// Why the reply ended; `pause_turn` means the server-side search paused.
    #[serde(default)]
    stop_reason: Option<String>,
    #[serde(default)]
    content: Vec<AnthropicBlock>,
    #[serde(default)]
    usage: Option<AnthropicUsage>,
}

#[derive(Deserialize)]
struct AnthropicBlock {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    input: Option<Value>,
    /// The pages a text block's claims cite.
    #[serde(default)]
    citations: Vec<Citation>,
    /// The pages a `web_search_tool_result` block found.
    #[serde(default)]
    content: Option<Value>,
}

#[derive(Deserialize)]
struct Citation {
    #[serde(default)]
    url: Option<String>,
}

#[derive(Deserialize)]
struct AnthropicUsage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    server_tool_use: Option<ServerToolUse>,
}

#[derive(Deserialize)]
struct ServerToolUse {
    #[serde(default)]
    web_search_requests: u64,
}

pub(crate) fn parse_anthropic(text: &str, max_tokens: u32) -> Result<ChatResponse, AiError> {
    let reply: AnthropicReply =
        serde_json::from_str(text).map_err(|error| AiError::Invalid(error.to_string()))?;
    let answer: String = reply
        .content
        .iter()
        .filter(|block| block.kind == "text")
        .filter_map(|block| block.text.as_deref())
        .collect::<Vec<_>>()
        .join("\n");
    let tool_calls: Vec<ToolCall> = reply
        .content
        .iter()
        .filter(|block| block.kind == "tool_use")
        .filter_map(|block| {
            Some(ToolCall {
                id: block.id.clone()?,
                name: block.name.clone()?,
                arguments: block.input.clone().unwrap_or_else(|| json!({})),
            })
        })
        .collect();
    let usage = reply.usage.unwrap_or(AnthropicUsage {
        input_tokens: 0,
        output_tokens: 0,
        server_tool_use: None,
    });
    let billed = Usage {
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
        searches: usage
            .server_tool_use
            .as_ref()
            .map_or(0, |tools| tools.web_search_requests),
    };
    if reply.stop_reason.as_deref() == Some("max_tokens") {
        // A stop at the limit is refused even when it left text: half a brief
        // is worse than an error that names the budget.
        return Err(AiError::Truncated {
            max_tokens,
            usage: billed,
        });
    }
    if reply.stop_reason.as_deref() == Some("pause_turn") {
        // The server-side search loop paused; the conversation cannot resume
        // without its tool blocks, so the call fails and the user asks again.
        return Err(AiError::incomplete(
            "the provider paused the web search; ask again",
            billed,
        ));
    }
    if answer.is_empty() && tool_calls.is_empty() {
        return Err(AiError::incomplete("the reply holds no text", billed));
    }
    Ok(ChatResponse {
        model: reply.model.unwrap_or_default(),
        text: answer,
        tool_calls,
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
        sources: sources_of(&reply.content),
        searches: billed.searches,
    })
}

/// The pages the reply used: the ones its text cites, or, when it cites none,
/// the ones its search found. Each page appears once, in order, and only an
/// http(s) page is kept, so untrusted text cannot become a `javascript:` link.
fn sources_of(blocks: &[AnthropicBlock]) -> Vec<String> {
    let mut cited: Vec<String> = Vec::new();
    let mut found: Vec<String> = Vec::new();
    for block in blocks {
        for citation in &block.citations {
            if let Some(url) = citation.url.as_deref().filter(|url| is_web(url)) {
                push_once(&mut cited, url);
            }
        }
        if block.kind == "web_search_tool_result"
            && let Some(results) = block.content.as_ref().and_then(Value::as_array)
        {
            for result in results {
                if let Some(url) = result
                    .get("url")
                    .and_then(Value::as_str)
                    .filter(|url| is_web(url))
                {
                    push_once(&mut found, url);
                }
            }
        }
    }
    if cited.is_empty() { found } else { cited }
}

/// Whether `url` is a page a browser should follow.
fn is_web(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|parsed| matches!(parsed.scheme(), "http" | "https"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::{Kind, Message, Role};

    use super::super::support::{call, config, request, tool};
    use super::*;

    #[test]
    fn an_anthropic_body_keeps_the_system_prompt_apart() {
        let body = anthropic_body(&config(Kind::Anthropic), &request());

        assert_eq!(body["system"], json!("Be brief."));
        assert_eq!(body["messages"][0]["role"], json!("user"));
        assert_eq!(body["max_tokens"], json!(64));
        assert!(body["messages"][0].get("system").is_none());
    }

    #[test]
    fn an_anthropic_reply_yields_text_and_tokens() {
        let reply = parse_anthropic(
            r#"{"model":"a-model","content":[{"type":"text","text":"Hi"},
                {"type":"text","text":"there"}],
                "usage":{"input_tokens":12,"output_tokens":34}}"#,
            64,
        )
        .expect("parse");

        assert_eq!(reply.text, "Hi\nthere");
        assert_eq!(reply.input_tokens, 12);
        assert_eq!(reply.output_tokens, 34);
    }

    #[test]
    fn an_anthropic_reply_that_stops_at_the_limit_names_the_budget() {
        let error = parse_anthropic(
            r#"{"model":"a-model","stop_reason":"max_tokens",
                "content":[{"type":"text","text":"Half a brief"}],
                "usage":{"input_tokens":5,"output_tokens":64}}"#,
            64,
        )
        .expect_err("a stopped reply is not an answer");

        assert!(
            matches!(error, AiError::Truncated { max_tokens: 64, .. }),
            "{error:?}"
        );
        assert_eq!(error.usage().expect("billed").output_tokens, 64);
        assert!(error.to_string().contains("all 64 reply tokens"), "{error}");
    }

    #[test]
    fn an_anthropic_reply_that_stops_without_text_is_truncated() {
        let error = parse_anthropic(
            r#"{"model":"a-model","stop_reason":"max_tokens","content":[],
                "usage":{"input_tokens":5,"output_tokens":600}}"#,
            600,
        )
        .expect_err("a stopped reply is not an answer");

        assert!(
            matches!(
                error,
                AiError::Truncated {
                    max_tokens: 600,
                    ..
                }
            ),
            "{error:?}"
        );
    }

    #[test]
    fn the_search_tool_is_offered_only_when_asked_for() {
        let mut request = request();
        request.web_search = true;

        let body = anthropic_body(&config(Kind::Anthropic), &request);
        assert_eq!(body["tools"][0]["type"], json!("web_search_20260209"));
        assert_eq!(body["tools"][0]["max_uses"], json!(1));

        request.web_search = false;
        let plain = anthropic_body(&config(Kind::Anthropic), &request);
        assert!(
            plain.get("tools").is_none(),
            "no tool at all when none is used"
        );
    }

    #[test]
    fn a_searched_reply_names_the_pages_it_used() {
        let reply = parse_anthropic(
            r#"{"model":"a-model","content":[
                {"type":"web_search_tool_result","content":[
                    {"type":"web_search_result","url":"https://example.com/one","title":"One"}]},
                {"type":"text","text":"One rose.",
                 "citations":[{"type":"web_search_result_location",
                               "url":"https://example.com/one","title":"One"},
                              {"type":"web_search_result_location",
                               "url":"https://example.com/two","title":"Two"}]}],
                "usage":{"input_tokens":5,"output_tokens":6}}"#,
            64,
        )
        .expect("parse");

        assert_eq!(
            reply.sources,
            vec!["https://example.com/one", "https://example.com/two"]
        );
    }

    #[test]
    fn a_searched_reply_counts_the_searches_it_ran() {
        let reply = parse_anthropic(
            r#"{"model":"a-model","content":[{"type":"text","text":"One rose."}],
                "usage":{"input_tokens":5,"output_tokens":6,
                         "server_tool_use":{"web_search_requests":1}}}"#,
            64,
        )
        .expect("parse");

        assert_eq!(reply.searches, 1);
    }

    #[test]
    fn citations_win_over_found_pages_and_only_web_schemes_are_kept() {
        let reply = parse_anthropic(
            r#"{"model":"a-model","content":[
                {"type":"web_search_tool_result","content":[
                    {"type":"web_search_result","url":"https://example.com/found"}]},
                {"type":"text","text":"One rose.","citations":[
                    {"type":"web_search_result_location","url":"https://example.com/cited"},
                    {"type":"web_search_result_location","url":"javascript:alert(1)"}]}],
                "usage":{"input_tokens":5,"output_tokens":6,
                         "server_tool_use":{"web_search_requests":1}}}"#,
            64,
        )
        .expect("parse");

        assert_eq!(reply.sources, vec!["https://example.com/cited"]);
    }

    #[test]
    fn a_paused_search_turn_is_not_an_answer() {
        let paused = parse_anthropic(
            r#"{"model":"a-model","stop_reason":"pause_turn",
                "content":[{"type":"server_tool_use","id":"srv-1","name":"web_search"}],
                "usage":{"input_tokens":5,"output_tokens":6,
                         "server_tool_use":{"web_search_requests":1}}}"#,
            64,
        );

        let usage = paused
            .expect_err("a pause is not an answer")
            .usage()
            .expect("the billed usage survives the failure");
        assert_eq!(usage.input_tokens, 5);
        assert_eq!(usage.output_tokens, 6);
        assert_eq!(usage.searches, 1);
    }

    #[test]
    fn an_anthropic_body_carries_tools_and_tool_results() {
        let mut request = request();
        request.tools = vec![tool()];
        request.messages.push(Message {
            role: Role::Assistant,
            content: "Let me look.".to_owned(),
            tool_calls: vec![call()],
            tool_call_id: None,
            tool_error: false,
        });
        request
            .messages
            .push(Message::tool("call-1", "{\"cash\": 1}"));

        let body = anthropic_body(&config(Kind::Anthropic), &request);

        assert_eq!(body["tools"][0]["name"], json!("holdings"));
        assert_eq!(body["tools"][0]["input_schema"]["type"], json!("object"));
        assert_eq!(body["messages"][1]["content"][1]["type"], json!("tool_use"));
        assert_eq!(
            body["messages"][2]["content"][0]["type"],
            json!("tool_result")
        );
        assert_eq!(
            body["messages"][2]["content"][0]["tool_use_id"],
            json!("call-1")
        );
    }

    #[test]
    fn parallel_tool_results_travel_in_one_message() {
        let mut request = request();
        let mut second = call();
        second.id = "call-2".to_owned();
        request.messages.push(Message {
            role: Role::Assistant,
            content: String::new(),
            tool_calls: vec![call(), second],
            tool_call_id: None,
            tool_error: false,
        });
        request
            .messages
            .push(Message::tool("call-1", "{\"cash\": 1}"));
        request.messages.push(Message::tool_error(
            "call-2",
            "{\"error\": \"unknown tool\"}",
        ));

        let body = anthropic_body(&config(Kind::Anthropic), &request);

        let results = body["messages"][2]["content"]
            .as_array()
            .expect("one user message holds both results");
        assert_eq!(results.len(), 2);
        assert_eq!(results[1]["tool_use_id"], json!("call-2"));
        assert_eq!(results[1]["is_error"], json!(true));
        assert_eq!(body["messages"].as_array().expect("messages").len(), 3);
    }

    #[test]
    fn an_anthropic_reply_reads_tool_use() {
        let reply = parse_anthropic(
            r#"{"model":"a-model","content":[{"type":"text","text":"Checking"},
                {"type":"tool_use","id":"call-1","name":"holdings","input":{"portfolio_id":1}}],
                "usage":{"input_tokens":3,"output_tokens":4}}"#,
            64,
        )
        .expect("parse");

        assert_eq!(reply.text, "Checking");
        assert_eq!(reply.tool_calls, [call()]);
    }

    #[test]
    fn a_tool_only_reply_is_accepted() {
        let reply = parse_anthropic(
            r#"{"content":[{"type":"tool_use","id":"call-1","name":"holdings","input":{}}]}"#,
            64,
        )
        .expect("parse");

        assert_eq!(reply.text, "");
        assert_eq!(reply.tool_calls.len(), 1);
    }
}
