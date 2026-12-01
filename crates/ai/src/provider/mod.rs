//! The two provider wire formats: Anthropic's Messages API and the `OpenAI`
//! chat-completions API that `OpenAI` and Ollama both speak.

use std::time::Duration;

use reqwest::{Client, StatusCode};
use serde_json::Value;
use url::Url;

/// Which wire format a provider speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Anthropic's Messages API.
    Anthropic,
    /// The `OpenAI` chat-completions API, which `OpenAI` and Ollama share.
    OpenAiCompatible,
}

impl Kind {
    /// Whether this provider offers its own web search.
    #[must_use]
    pub fn supports_web_search(self) -> bool {
        match self {
            Self::Anthropic => true,
            Self::OpenAiCompatible => false,
        }
    }

    /// The stored name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::OpenAiCompatible => "openai",
        }
    }

    /// The kind named `text`, if there is one.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "anthropic" => Some(Self::Anthropic),
            "openai" => Some(Self::OpenAiCompatible),
            _ => None,
        }
    }
}

/// Where and how to call one provider.
#[derive(Clone, PartialEq, Eq)]
pub struct Config {
    /// The wire format.
    pub kind: Kind,
    /// The endpoint root; the API path is appended to it.
    pub base: Url,
    /// The model id the provider knows.
    pub model: String,
    /// The API key; a local Ollama endpoint needs none.
    pub key: Option<String>,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Config")
            .field("kind", &self.kind)
            .field("base", &self.base)
            .field("model", &self.model)
            .field("key", &self.key.as_ref().map(|_| "<set>"))
            .finish()
    }
}

/// Who wrote a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The person asking.
    User,
    /// The model answering earlier in the conversation.
    Assistant,
    /// A tool result answering the model's request.
    Tool,
}

/// One tool the model may call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolDef {
    /// The tool's name.
    pub name: String,
    /// What it answers.
    pub description: String,
    /// The JSON schema of its input.
    pub input_schema: Value,
}

/// One tool call the model asked for, or the answer to one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    /// The provider's id for the call.
    pub id: String,
    /// The tool's name.
    pub name: String,
    /// The arguments, as JSON.
    pub arguments: Value,
}

/// One message of the conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// Who wrote it.
    pub role: Role,
    /// The text.
    pub content: String,
    /// The tool calls an assistant message asked for.
    pub tool_calls: Vec<ToolCall>,
    /// The call a tool message answers.
    pub tool_call_id: Option<String>,
    /// Whether a tool message reports a failure.
    pub tool_error: bool,
}

impl Message {
    /// A message from the person asking.
    #[must_use]
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            tool_error: false,
        }
    }

    /// A tool result answering `id`.
    #[must_use]
    pub fn tool(id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: Role::Tool,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: Some(id.into()),
            tool_error: false,
        }
    }

    /// A tool result that reports a failure, so the provider flags it as one.
    #[must_use]
    pub fn tool_error(id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            tool_error: true,
            ..Self::tool(id, content)
        }
    }
}

/// One completion request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatRequest {
    /// Instructions that apply to the whole conversation.
    pub system: Option<String>,
    /// The conversation, oldest first.
    pub messages: Vec<Message>,
    /// The tools the model may call.
    pub tools: Vec<ToolDef>,
    /// The answer length limit.
    pub max_tokens: u32,
    /// Whether the provider's own web search may be used.
    pub web_search: bool,
}

/// One completion as the provider answered it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatResponse {
    /// The model that answered; providers may resolve an alias.
    pub model: String,
    /// The answer text; empty when the model only asked for tools.
    pub text: String,
    /// The tools the model asked to call.
    pub tool_calls: Vec<ToolCall>,
    /// The input tokens the provider counted.
    pub input_tokens: u64,
    /// The output tokens the provider counted.
    pub output_tokens: u64,
    /// The pages the provider's web search used, when it searched.
    pub sources: Vec<String>,
    /// How many searches the provider ran and billed.
    pub searches: u64,
}

/// Whether `model` accepts the current web-search tool. The provider offers the
/// tool from these families on; an older model rejects the request outright.
#[must_use]
pub fn web_search_capable(model: &str) -> bool {
    const FAMILIES: &[&str] = &[
        "claude-fable-5",
        "claude-opus-5",
        "claude-opus-4-8",
        "claude-opus-4-7",
        "claude-opus-4-6",
        "claude-sonnet-5",
        "claude-sonnet-4-6",
    ];
    FAMILIES.iter().any(|family| model.starts_with(family))
}

/// What a reply cost, when the provider reported it beside a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Usage {
    /// The input tokens the provider counted.
    pub input_tokens: u64,
    /// The output tokens the provider counted.
    pub output_tokens: u64,
    /// How many searches the provider ran and billed.
    pub searches: u64,
}

/// Why a call failed.
#[derive(Debug, thiserror::Error)]
pub enum AiError {
    /// The provider billed the call but gave no usable answer; the usage rides
    /// along so its cost still reaches the log and the monthly cap.
    #[error("{message}")]
    Incomplete {
        /// What went wrong.
        message: String,
        /// What the provider billed for it.
        usage: Usage,
    },
    /// No provider is configured, or the chosen one has no key.
    #[error("the AI provider is not configured")]
    NotConfigured,
    /// The provider asked to be left alone for a while.
    #[error("the AI provider is rate limited; try again later")]
    RateLimited,
    /// The provider refused the call, such as a rejected API key.
    #[error("the AI provider refused the call: {0}")]
    Refused(String),
    /// The provider could not be reached or failed.
    #[error("the AI provider could not be reached: {0}")]
    Unavailable(String),
    /// The reply was not the shape the API documents.
    #[error("the AI provider answered something unreadable: {0}")]
    Invalid(String),
}

impl AiError {
    /// A reply the provider billed but could not use.
    #[must_use]
    pub fn incomplete(message: impl Into<String>, usage: Usage) -> Self {
        Self::Incomplete {
            message: message.into(),
            usage,
        }
    }

    /// What the provider billed for a failed call, when it said so.
    #[must_use]
    pub fn usage(&self) -> Option<Usage> {
        match self {
            Self::Incomplete { usage, .. } => Some(*usage),
            _ => None,
        }
    }
}

mod wire;

use wire::{anthropic_body, openai_body, parse_anthropic, parse_openai};

const ANTHROPIC_PATH: &[&str] = &["v1", "messages"];
const OPENAI_PATH: &[&str] = &["chat", "completions"];
const ANTHROPIC_VERSION: &str = "2023-06-01";
const TIMEOUT: Duration = Duration::from_secs(120);
/// How much of a provider's error text reaches the log and the response.
const ERROR_CHARS: usize = 200;

/// Calls the configured provider once.
pub async fn complete(config: &Config, request: &ChatRequest) -> Result<ChatResponse, AiError> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let http = Client::builder()
        .timeout(TIMEOUT)
        .build()
        .map_err(|error| AiError::Unavailable(error.without_url().to_string()))?;
    let path = match config.kind {
        Kind::Anthropic => ANTHROPIC_PATH,
        Kind::OpenAiCompatible => OPENAI_PATH,
    };
    let body = match config.kind {
        Kind::Anthropic => anthropic_body(config, request),
        Kind::OpenAiCompatible => openai_body(config, request),
    };
    let mut call = http.post(endpoint(&config.base, path)).json(&body);
    call = match config.kind {
        Kind::Anthropic => {
            let key = config.key.as_deref().ok_or(AiError::NotConfigured)?;
            call.header("x-api-key", key)
                .header("anthropic-version", ANTHROPIC_VERSION)
        }
        Kind::OpenAiCompatible => match &config.key {
            Some(key) => call.bearer_auth(key),
            None => call,
        },
    };
    let response = call
        .send()
        .await
        .map_err(|error| AiError::Unavailable(error.without_url().to_string()))?;
    let status = response.status();
    let text = response
        .text()
        .await
        .map_err(|error| AiError::Unavailable(error.without_url().to_string()))?;
    if status.is_success() {
        return match config.kind {
            Kind::Anthropic => parse_anthropic(&text),
            Kind::OpenAiCompatible => parse_openai(&text),
        };
    }
    Err(failure(status, &text))
}

/// The base URL with the API path appended.
fn endpoint(base: &Url, path: &[&str]) -> Url {
    let mut url = base.clone();
    url.path_segments_mut()
        .expect("an http URL has path segments")
        .pop_if_empty()
        .extend(path);
    url
}

/// The error a failed status stands for, with the provider's own message.
fn failure(status: StatusCode, body: &str) -> AiError {
    if status == StatusCode::TOO_MANY_REQUESTS {
        return AiError::RateLimited;
    }
    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        return AiError::Refused("the provider rejected the API key".to_owned());
    }
    AiError::Unavailable(format!("the provider answered {status}: {}", message(body)))
}

/// The provider's error message, or the start of the body when it carries none.
fn message(body: &str) -> String {
    let parsed: Option<Value> = serde_json::from_str(body).ok();
    let text = parsed
        .as_ref()
        .and_then(|value| value.pointer("/error/message"))
        .or_else(|| parsed.as_ref().and_then(|value| value.get("message")))
        .and_then(Value::as_str)
        .unwrap_or(body);
    let text = text.trim();
    match text.char_indices().nth(ERROR_CHARS) {
        Some((end, _)) => text[..end].to_owned(),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_half_url_gets_the_api_path() {
        let base = Url::parse("https://api.openai.com/v1").expect("url");

        assert_eq!(
            endpoint(&base, OPENAI_PATH).as_str(),
            "https://api.openai.com/v1/chat/completions"
        );
    }
}
