//! The two provider wire formats: Anthropic's Messages API and the `OpenAI`
//! chat-completions API that `OpenAI` and Ollama both speak.

use std::time::Duration;

use reqwest::{Client, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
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
}

impl Role {
    fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }
}

/// One message of the conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// Who wrote it.
    pub role: Role,
    /// The text.
    pub content: String,
}

/// One completion request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatRequest {
    /// Instructions that apply to the whole conversation.
    pub system: Option<String>,
    /// The conversation, oldest first.
    pub messages: Vec<Message>,
    /// The answer length limit.
    pub max_tokens: u32,
}

/// One completion as the provider answered it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatResponse {
    /// The model that answered; providers may resolve an alias.
    pub model: String,
    /// The answer text.
    pub text: String,
    /// The input tokens the provider counted.
    pub input_tokens: u64,
    /// The output tokens the provider counted.
    pub output_tokens: u64,
}

/// Why a call failed.
#[derive(Debug, thiserror::Error)]
pub enum AiError {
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

/// The Anthropic request body; the system prompt travels beside the messages.
fn anthropic_body(config: &Config, request: &ChatRequest) -> Value {
    let messages: Vec<Value> = request
        .messages
        .iter()
        .map(|message| json!({ "role": message.role.as_str(), "content": message.content }))
        .collect();
    let mut body = json!({
        "model": config.model,
        "max_tokens": request.max_tokens,
        "messages": messages,
    });
    if let Some(system) = &request.system {
        body["system"] = json!(system);
    }
    body
}

/// The `OpenAI` request body; the system prompt is the first message.
fn openai_body(config: &Config, request: &ChatRequest) -> Value {
    let mut messages: Vec<Value> = Vec::with_capacity(request.messages.len() + 1);
    if let Some(system) = &request.system {
        messages.push(json!({ "role": "system", "content": system }));
    }
    messages.extend(
        request
            .messages
            .iter()
            .map(|message| json!({ "role": message.role.as_str(), "content": message.content })),
    );
    json!({
        "model": config.model,
        "max_tokens": request.max_tokens,
        "messages": messages,
    })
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
}

#[derive(Deserialize)]
struct AnthropicUsage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
}

fn parse_anthropic(text: &str) -> Result<ChatResponse, AiError> {
    let reply: AnthropicReply =
        serde_json::from_str(text).map_err(|error| AiError::Invalid(error.to_string()))?;
    let answer: String = reply
        .content
        .iter()
        .filter(|block| block.kind == "text")
        .filter_map(|block| block.text.as_deref())
        .collect::<Vec<_>>()
        .join("\n");
    if answer.is_empty() {
        return Err(AiError::Invalid("the reply holds no text".to_owned()));
    }
    let usage = reply.usage.unwrap_or(AnthropicUsage {
        input_tokens: 0,
        output_tokens: 0,
    });
    Ok(ChatResponse {
        model: reply.model.unwrap_or_default(),
        text: answer,
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
    })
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
}

#[derive(Deserialize)]
struct OpenAiMessage {
    #[serde(default)]
    content: Option<String>,
}

#[derive(Deserialize)]
struct OpenAiUsage {
    #[serde(default)]
    prompt_tokens: u64,
    #[serde(default)]
    completion_tokens: u64,
}

fn parse_openai(text: &str) -> Result<ChatResponse, AiError> {
    let reply: OpenAiReply =
        serde_json::from_str(text).map_err(|error| AiError::Invalid(error.to_string()))?;
    let answer = reply
        .choices
        .into_iter()
        .find_map(|choice| choice.message.content)
        .unwrap_or_default();
    if answer.is_empty() {
        return Err(AiError::Invalid("the reply holds no text".to_owned()));
    }
    let usage = reply.usage.unwrap_or(OpenAiUsage {
        prompt_tokens: 0,
        completion_tokens: 0,
    });
    Ok(ChatResponse {
        model: reply.model.unwrap_or_default(),
        text: answer,
        input_tokens: usage.prompt_tokens,
        output_tokens: usage.completion_tokens,
    })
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

    fn config(kind: Kind) -> Config {
        Config {
            kind,
            base: Url::parse(match kind {
                Kind::Anthropic => "https://api.anthropic.com",
                Kind::OpenAiCompatible => "https://api.openai.com/v1",
            })
            .expect("url"),
            model: "a-model".to_owned(),
            key: Some("secret".to_owned()),
        }
    }

    fn request() -> ChatRequest {
        ChatRequest {
            system: Some("Be brief.".to_owned()),
            messages: vec![Message {
                role: Role::User,
                content: "Hello".to_owned(),
            }],
            max_tokens: 64,
        }
    }

    #[test]
    fn an_anthropic_body_keeps_the_system_prompt_apart() {
        let body = anthropic_body(&config(Kind::Anthropic), &request());

        assert_eq!(body["system"], json!("Be brief."));
        assert_eq!(body["messages"][0]["role"], json!("user"));
        assert_eq!(body["max_tokens"], json!(64));
        assert!(body["messages"][0].get("system").is_none());
    }

    #[test]
    fn an_openai_body_puts_the_system_prompt_first() {
        let body = openai_body(&config(Kind::OpenAiCompatible), &request());

        assert_eq!(body["messages"][0]["role"], json!("system"));
        assert_eq!(body["messages"][1]["content"], json!("Hello"));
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
    fn an_openai_reply_yields_text_and_tokens() {
        let reply = parse_openai(
            r#"{"model":"a-model","choices":[{"message":{"role":"assistant","content":"Hi"}}],
                "usage":{"prompt_tokens":7,"completion_tokens":9}}"#,
        )
        .expect("parse");

        assert_eq!(reply.text, "Hi");
        assert_eq!(reply.input_tokens, 7);
        assert_eq!(reply.output_tokens, 9);
    }

    #[test]
    fn a_reply_without_text_is_refused() {
        assert!(matches!(
            parse_openai(r#"{"choices":[]}"#),
            Err(AiError::Invalid(_))
        ));
    }

    #[test]
    fn a_half_url_gets_the_api_path() {
        let base = Url::parse("https://api.openai.com/v1").expect("url");

        assert_eq!(
            endpoint(&base, OPENAI_PATH).as_str(),
            "https://api.openai.com/v1/chat/completions"
        );
    }
}
