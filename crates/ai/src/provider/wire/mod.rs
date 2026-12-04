//! The request bodies and reply parsers of the two supported wire formats.

mod anthropic;
mod openai;

pub(super) use anthropic::{anthropic_body, parse_anthropic};
pub(super) use openai::{openai_body, parse_openai};

#[cfg(test)]
mod support {
    use serde_json::json;
    use url::Url;

    use crate::{ChatRequest, Kind, Message, ToolCall, ToolDef};

    use super::super::Config;

    pub(super) fn config(kind: Kind) -> Config {
        Config {
            kind,
            base: Url::parse(match kind {
                Kind::Anthropic => "https://api.anthropic.com",
                Kind::OpenAiCompatible => "https://api.openai.com/v1",
                Kind::OpenCodeGo => "https://opencode.ai/inference/go/openai/v1",
            })
            .expect("url"),
            model: "a-model".to_owned(),
            key: Some("secret".to_owned()),
        }
    }

    pub(super) fn request() -> ChatRequest {
        ChatRequest {
            system: Some("Be brief.".to_owned()),
            session: None,
            messages: vec![Message::user("Hello")],
            tools: Vec::new(),
            max_tokens: 64,
            web_search: false,
        }
    }

    pub(super) fn tool() -> ToolDef {
        ToolDef {
            name: "holdings".to_owned(),
            description: "What the portfolio holds.".to_owned(),
            input_schema: json!({"type": "object", "properties": {}}),
        }
    }

    pub(super) fn call() -> ToolCall {
        ToolCall {
            id: "call-1".to_owned(),
            name: "holdings".to_owned(),
            arguments: json!({"portfolio_id": 1}),
        }
    }
}
