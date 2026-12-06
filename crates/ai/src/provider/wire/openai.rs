//! The `OpenAI`-compatible chat wire format, shared by `OpenAI`, Ollama, and
//! `OpenCode` Go.

use serde::Deserialize;
use serde_json::{Value, json};

use super::super::{AiError, ChatRequest, ChatResponse, Config, Role, ToolCall, Usage};

/// The `OpenAI` request body; the system prompt is the first message.
pub(crate) fn openai_body(config: &Config, request: &ChatRequest) -> Value {
    let mut messages: Vec<Value> = Vec::with_capacity(request.messages.len() + 1);
    if let Some(system) = &request.system {
        messages.push(json!({ "role": "system", "content": system }));
    }
    messages.extend(request.messages.iter().map(|message| match message.role {
        Role::User => json!({ "role": "user", "content": message.content }),
        Role::Assistant => {
            let mut body = json!({
                "role": "assistant",
                "content": if message.content.is_empty() {
                    Value::Null
                } else {
                    json!(message.content)
                },
            });
            if !message.tool_calls.is_empty() {
                body["tool_calls"] = json!(
                    message
                        .tool_calls
                        .iter()
                        .map(|call| json!({
                            "id": call.id,
                            "type": "function",
                            "function": {
                                "name": call.name,
                                "arguments": call.arguments.to_string(),
                            },
                        }))
                        .collect::<Vec<_>>()
                );
            }
            body
        }
        Role::Tool => json!({
            "role": "tool",
            "tool_call_id": message.tool_call_id,
            "content": message.content,
        }),
    }));
    let mut body = json!({
        "model": config.model,
        "max_tokens": request.max_tokens,
        "messages": messages,
    });
    if !request.tools.is_empty() {
        body["tools"] = json!(
            request
                .tools
                .iter()
                .map(|tool| json!({
                    "type": "function",
                    "function": {
                        "name": tool.name,
                        "description": tool.description,
                        "parameters": tool.input_schema,
                    },
                }))
                .collect::<Vec<_>>()
        );
    }
    body
}

#[derive(Deserialize)]
struct OpenAiReply {
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    choices: Vec<OpenAiChoice>,
    #[serde(default)]
    usage: Option<OpenAiUsage>,
}

#[derive(Deserialize)]
struct OpenAiChoice {
    message: OpenAiMessage,
    /// Why the reply ended; `length` means it stopped at the reply limit.
    #[serde(default)]
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct OpenAiMessage {
    #[serde(default)]
    content: Option<String>,
    /// The model's thinking, which some reasoning models return beside the
    /// answer and most gateways count against the reply limit.
    #[serde(default)]
    reasoning_content: Option<String>,
    #[serde(default)]
    tool_calls: Vec<OpenAiToolCall>,
}

#[derive(Deserialize)]
struct OpenAiToolCall {
    id: String,
    function: OpenAiFunction,
}

#[derive(Deserialize)]
struct OpenAiFunction {
    name: String,
    #[serde(default)]
    arguments: String,
}

#[derive(Deserialize)]
struct OpenAiUsage {
    #[serde(default)]
    prompt_tokens: u64,
    #[serde(default)]
    completion_tokens: u64,
}

pub(crate) fn parse_openai(text: &str, max_tokens: u32) -> Result<ChatResponse, AiError> {
    let reply: OpenAiReply =
        serde_json::from_str(text).map_err(|error| AiError::Invalid(error.to_string()))?;
    let usage = reply.usage.map_or_else(Usage::default, |usage| Usage {
        input_tokens: usage.prompt_tokens,
        output_tokens: usage.completion_tokens,
        searches: 0,
    });
    let choice = reply.choices.into_iter().next();
    let finish = choice
        .as_ref()
        .and_then(|choice| choice.finish_reason.clone());
    let message = choice.map(|choice| choice.message);
    // A stop at the limit is refused even when it left text: half a brief is
    // worse than an error that names the budget.
    if finish.as_deref() == Some("length") {
        return Err(AiError::Truncated { max_tokens, usage });
    }
    let answer = message
        .as_ref()
        .and_then(|message| message.content.clone())
        .unwrap_or_default();
    let reasoned = message
        .as_ref()
        .and_then(|message| message.reasoning_content.as_deref())
        .is_some_and(|text| !text.trim().is_empty());
    let tool_calls = message
        .map(|message| message.tool_calls)
        .unwrap_or_default()
        .into_iter()
        .map(|call| {
            let arguments = if call.function.arguments.trim().is_empty() {
                json!({})
            } else {
                serde_json::from_str(&call.function.arguments)
                    .map_err(|error| AiError::Invalid(error.to_string()))?
            };
            Ok(ToolCall {
                id: call.id,
                name: call.function.name,
                arguments,
            })
        })
        .collect::<Result<Vec<_>, AiError>>()?;
    if answer.is_empty() && tool_calls.is_empty() {
        if reasoned {
            return Err(AiError::ReasoningOnly { usage });
        }
        return Err(AiError::Invalid("the reply holds no text".to_owned()));
    }
    Ok(ChatResponse {
        model: reply.model.unwrap_or_default(),
        text: answer,
        tool_calls,
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
        // The chat-completions API has no built-in search to cite.
        sources: Vec::new(),
        searches: 0,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::{Kind, Message};

    use super::super::support::{call, config, request, tool};
    use super::*;

    #[test]
    fn an_openai_body_puts_the_system_prompt_first() {
        let body = openai_body(&config(Kind::OpenAiCompatible), &request());

        assert_eq!(body["messages"][0]["role"], json!("system"));
        assert_eq!(body["messages"][1]["content"], json!("Hello"));
    }

    #[test]
    fn an_openai_reply_yields_text_and_tokens() {
        let reply = parse_openai(
            r#"{"model":"a-model","choices":[{"message":{"role":"assistant","content":"Hi"}}],
                "usage":{"prompt_tokens":7,"completion_tokens":9}}"#,
            64,
        )
        .expect("parse");

        assert_eq!(reply.text, "Hi");
        assert_eq!(reply.input_tokens, 7);
        assert_eq!(reply.output_tokens, 9);
    }

    #[test]
    fn a_reply_without_text_is_refused() {
        assert!(matches!(
            parse_openai(r#"{"choices":[]}"#, 64),
            Err(AiError::Invalid(_))
        ));
    }

    #[test]
    fn a_whitespace_reply_is_left_to_the_caller() {
        // The digest turns a blank brief into its own error; the wire must not
        // pre-empt that with an unreadable-reply failure.
        let reply = parse_openai(
            r#"{"choices":[{"message":{"role":"assistant","content":"   "}}]}"#,
            2_000,
        )
        .expect("parse");

        assert_eq!(reply.text, "   ");
    }

    #[test]
    fn a_reply_that_stops_at_the_limit_names_the_budget() {
        let error = parse_openai(
            r#"{"model":"a-model","choices":[{"message":{"content":"Half a brief"},
                "finish_reason":"length"}],
                "usage":{"prompt_tokens":5,"completion_tokens":64}}"#,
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
    fn a_reply_that_stops_without_text_is_truncated() {
        let error = parse_openai(
            r#"{"choices":[{"message":{"content":""},"finish_reason":"length"}]}"#,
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
    fn a_reasoning_only_reply_is_named() {
        let error = parse_openai(
            r#"{"choices":[{"message":{"content":"","reasoning_content":"Weighing the book"},
                "finish_reason":"stop"}],
                "usage":{"prompt_tokens":7,"completion_tokens":12}}"#,
            600,
        )
        .expect_err("reasoning alone is not an answer");

        assert!(matches!(error, AiError::ReasoningOnly { .. }), "{error:?}");
        assert_eq!(error.usage().expect("billed").output_tokens, 12);
        assert!(error.to_string().contains("only reasoning"), "{error}");
    }

    #[test]
    fn an_openai_body_carries_function_tools_and_tool_calls() {
        let mut request = request();
        request.tools = vec![tool()];
        request.messages.push(Message {
            role: crate::Role::Assistant,
            content: String::new(),
            tool_calls: vec![call()],
            tool_call_id: None,
            tool_error: false,
        });
        request
            .messages
            .push(Message::tool("call-1", "{\"cash\": 1}"));

        let body = openai_body(&config(Kind::OpenAiCompatible), &request);

        assert_eq!(body["tools"][0]["type"], json!("function"));
        assert_eq!(
            body["tools"][0]["function"]["parameters"]["type"],
            json!("object")
        );
        assert_eq!(body["messages"][2]["tool_calls"][0]["id"], json!("call-1"));
        assert_eq!(
            body["messages"][2]["tool_calls"][0]["function"]["arguments"],
            json!("{\"portfolio_id\":1}")
        );
        assert_eq!(body["messages"][3]["role"], json!("tool"));
        assert_eq!(body["messages"][3]["tool_call_id"], json!("call-1"));
    }

    #[test]
    fn an_openai_reply_reads_tool_calls() {
        let reply = parse_openai(
            r#"{"model":"a-model","choices":[{"message":{"role":"assistant","content":null,
                "tool_calls":[{"id":"call-1","type":"function",
                "function":{"name":"holdings","arguments":"{\"portfolio_id\":1}"}}]}}]}"#,
            64,
        )
        .expect("parse");

        assert_eq!(reply.text, "");
        assert_eq!(reply.tool_calls, [call()]);
    }
}
