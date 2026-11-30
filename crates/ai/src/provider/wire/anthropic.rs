//! The Anthropic Messages wire format.

use serde::Deserialize;
use serde_json::{Value, json};

use super::super::{AiError, ChatRequest, ChatResponse, Config, Role, ToolCall};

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
    if !request.tools.is_empty() {
        body["tools"] = json!(
            request
                .tools
                .iter()
                .map(|tool| json!({
                    "name": tool.name,
                    "description": tool.description,
                    "input_schema": tool.input_schema,
                }))
                .collect::<Vec<_>>()
        );
    }
    body
}

#[derive(Deserialize)]
struct AnthropicReply {
    #[serde(default)]
    model: Option<String>,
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
}

#[derive(Deserialize)]
struct AnthropicUsage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
}

pub(crate) fn parse_anthropic(text: &str) -> Result<ChatResponse, AiError> {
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
    if answer.is_empty() && tool_calls.is_empty() {
        return Err(AiError::Invalid("the reply holds no text".to_owned()));
    }
    let usage = reply.usage.unwrap_or(AnthropicUsage {
        input_tokens: 0,
        output_tokens: 0,
    });
    Ok(ChatResponse {
        model: reply.model.unwrap_or_default(),
        text: answer,
        tool_calls,
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
    })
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
        )
        .expect("parse");

        assert_eq!(reply.text, "Hi\nthere");
        assert_eq!(reply.input_tokens, 12);
        assert_eq!(reply.output_tokens, 34);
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
        )
        .expect("parse");

        assert_eq!(reply.text, "Checking");
        assert_eq!(reply.tool_calls, [call()]);
    }

    #[test]
    fn a_tool_only_reply_is_accepted() {
        let reply = parse_anthropic(
            r#"{"content":[{"type":"tool_use","id":"call-1","name":"holdings","input":{}}]}"#,
        )
        .expect("parse");

        assert_eq!(reply.text, "");
        assert_eq!(reply.tool_calls.len(), 1);
    }
}
