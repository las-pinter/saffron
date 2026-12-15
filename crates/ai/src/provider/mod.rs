//! The provider wire formats: Anthropic's Messages API and the `OpenAI`
//! chat-completions API that `OpenAI`, Ollama, and `OpenCode` Go speak.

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
    /// `OpenCode` Go's OpenAI-compatible gateway, which asks for a session and
    /// a client User-Agent on each conversation.
    OpenCodeGo,
}

impl Kind {
    /// Whether this provider offers its own web search.
    #[must_use]
    pub fn supports_web_search(self) -> bool {
        match self {
            Self::Anthropic => true,
            Self::OpenAiCompatible | Self::OpenCodeGo => false,
        }
    }

    /// The stored name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::OpenAiCompatible => "openai",
            Self::OpenCodeGo => "opencode-go",
        }
    }

    /// The kind named `text`, if there is one.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "anthropic" => Some(Self::Anthropic),
            "openai" => Some(Self::OpenAiCompatible),
            "opencode-go" => Some(Self::OpenCodeGo),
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
    /// A stable id for the conversation, when the caller keeps one across the
    /// tool rounds that rebuild the request.
    pub session: Option<String>,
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
    /// The model stopped at the reply limit before it could answer.
    #[error(
        "the model used all {max_tokens} reply tokens before finishing its answer; raise this job's reply budget in Settings"
    )]
    Truncated {
        /// The reply limit the request sent.
        max_tokens: u32,
        /// What the provider billed for it.
        usage: Usage,
    },
    /// The model wrote only its reasoning and no answer.
    #[error(
        "the model returned only reasoning and no answer; try another model or raise this job's reply budget in Settings"
    )]
    ReasoningOnly {
        /// What the provider billed for it.
        usage: Usage,
    },
    /// The provider refused the call, such as a rejected API key.
    #[error("the AI provider refused the call: {0}")]
    Refused(String),
    /// The provider could not be reached or failed.
    #[error("the AI provider could not be reached: {0}")]
    Unavailable(String),
    /// The reply was not the shape the API documents.
    #[error("the AI provider answered something unreadable: {0}")]
    Invalid(String),
    /// The provider took the call but refused its web-search tool, because the
    /// model does not offer one. The request is not retried without the tool.
    #[error("the AI provider offers no web search for this model: {0}")]
    SearchRefused(String),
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
            Self::Incomplete { usage, .. }
            | Self::Truncated { usage, .. }
            | Self::ReasoningOnly { usage } => Some(*usage),
            _ => None,
        }
    }
}

mod wire;

use wire::{anthropic_body, openai_body, parse_anthropic, parse_openai};

const ANTHROPIC_PATH: &[&str] = &["v1", "messages"];
const OPENAI_PATH: &[&str] = &["chat", "completions"];
/// The Messages API version the wire speaks. The current published version is
/// `2026-10-21`; the request carries no sampling parameters, which that version
/// refuses.
const ANTHROPIC_VERSION: &str = "2026-10-21";
const TIMEOUT: Duration = Duration::from_secs(120);
/// How much of a provider's error text reaches the log and the response.
const ERROR_CHARS: usize = 200;
/// The hex digits of an `OpenCode` session id.
const HEX: &[u8; 16] = b"0123456789abcdef";
/// The client name `OpenCode` Go attributes a request to.
const OPENCODE_CLIENT: &str = "saffron";

/// Calls the configured provider once.
pub async fn complete(config: &Config, request: &ChatRequest) -> Result<ChatResponse, AiError> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let http = Client::builder()
        .timeout(TIMEOUT)
        .build()
        .map_err(|error| AiError::Unavailable(error.without_url().to_string()))?;
    let path = match config.kind {
        Kind::Anthropic => ANTHROPIC_PATH,
        Kind::OpenAiCompatible | Kind::OpenCodeGo => OPENAI_PATH,
    };
    let body = match config.kind {
        Kind::Anthropic => anthropic_body(config, request),
        Kind::OpenAiCompatible | Kind::OpenCodeGo => openai_body(config, request),
    };
    let url = endpoint(&config.base, path)
        .ok_or_else(|| AiError::Unavailable("the endpoint is not an http address".to_owned()))?;
    let mut call = http.post(url).json(&body);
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
        Kind::OpenCodeGo => {
            let key = config.key.as_deref().ok_or(AiError::NotConfigured)?;
            call.bearer_auth(key)
                .header(
                    reqwest::header::USER_AGENT,
                    concat!("saffron/", env!("CARGO_PKG_VERSION")),
                )
                .header("x-opencode-client", OPENCODE_CLIENT)
                .header("x-opencode-session", opencode_session(request))
        }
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
            Kind::Anthropic => parse_anthropic(&text, request.max_tokens),
            Kind::OpenAiCompatible | Kind::OpenCodeGo => parse_openai(&text, request.max_tokens),
        };
    }
    Err(failure(status, request.web_search, &text))
}

/// A stable session id for an `OpenCode` Go conversation. A caller that keeps
/// one conversation across tool rounds passes its own id; otherwise the first
/// message anchors it, because the later rounds only add messages.
fn opencode_session(request: &ChatRequest) -> String {
    use sha2::{Digest, Sha256};

    let mut digest = Sha256::new();
    if let Some(session) = &request.session {
        digest.update(session.as_bytes());
    } else if let Some(first) = request.messages.first() {
        digest.update(first.content.as_bytes());
    }
    let hash = digest.finalize();
    let mut id = String::from("ses_");
    for byte in hash.iter().take(16) {
        id.push(HEX[(byte >> 4) as usize] as char);
        id.push(HEX[(byte & 0x0f) as usize] as char);
    }
    id
}

/// The base URL with the API path appended; a base that cannot take a path is
/// refused rather than panicking.
fn endpoint(base: &Url, path: &[&str]) -> Option<Url> {
    let mut url = base.clone();
    let mut segments = url.path_segments_mut().ok()?;
    segments.pop_if_empty().extend(path);
    drop(segments);
    Some(url)
}

/// The error a failed status stands for, with the provider's own message. A
/// rejected request that offered the search tool is a refused search, not a
/// general failure: the model or the endpoint has no tool of that name.
fn failure(status: StatusCode, asked_search: bool, body: &str) -> AiError {
    if status == StatusCode::TOO_MANY_REQUESTS {
        return AiError::RateLimited;
    }
    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        return AiError::Refused("the provider rejected the API key".to_owned());
    }
    let message = message(body);
    // The provider names the rejected tool type in its message; anything else
    // that failed on a searched request is an ordinary failure.
    if asked_search
        && status == StatusCode::BAD_REQUEST
        && message.to_lowercase().contains("web_search")
    {
        return AiError::SearchRefused(message);
    }
    AiError::Unavailable(format!("the provider answered {status}: {message}"))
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

    fn request(first: &str) -> ChatRequest {
        ChatRequest {
            system: None,
            session: None,
            messages: vec![Message::user(first)],
            tools: Vec::new(),
            max_tokens: 64,
            web_search: false,
        }
    }

    #[test]
    fn opencode_go_parses_and_names_itself() {
        assert_eq!(Kind::parse("opencode-go"), Some(Kind::OpenCodeGo));
        assert_eq!(Kind::OpenCodeGo.as_str(), "opencode-go");
        assert!(!Kind::OpenCodeGo.supports_web_search());
    }

    #[test]
    fn an_opencode_session_follows_the_first_message() {
        let conversation = request("What should I do?");
        let session = opencode_session(&conversation);

        assert!(session.starts_with("ses_"), "{session}");
        assert_eq!(
            session,
            opencode_session(&conversation),
            "the same message keeps it"
        );

        let mut rounds = conversation.clone();
        rounds.messages.push(Message::user("A later tool round"));
        assert_eq!(
            session,
            opencode_session(&rounds),
            "the tool rounds keep the session"
        );

        assert_ne!(
            session,
            opencode_session(&request("Another question")),
            "a new conversation gets its own"
        );
    }

    #[test]
    fn an_opencode_session_prefers_the_callers_id() {
        let mut request = request("What should I do?");
        let mut other = request.clone();
        request.session = Some("conversation-1".to_owned());
        other.session = Some("conversation-2".to_owned());

        let session = opencode_session(&request);
        assert_eq!(
            session,
            opencode_session(&request),
            "the caller's id is stable"
        );
        assert_ne!(
            session,
            opencode_session(&other),
            "two conversations with the same first message stay apart"
        );
    }

    #[test]
    fn a_failed_status_carries_the_providers_message() {
        assert!(matches!(
            failure(StatusCode::TOO_MANY_REQUESTS, false, ""),
            AiError::RateLimited
        ));
        assert!(matches!(
            failure(StatusCode::UNAUTHORIZED, false, ""),
            AiError::Refused(_)
        ));
        // A body far longer than the cap proves the cut, not the body itself.
        let body = format!(r#"{{"error":{{"message":"{}"}}}}"#, "x".repeat(1000));
        let AiError::Unavailable(message) =
            failure(StatusCode::INTERNAL_SERVER_ERROR, false, &body)
        else {
            panic!("a server failure is unavailable");
        };
        assert_eq!(message.matches('x').count(), 200, "the text is cut to 200");
    }

    #[test]
    fn a_base_that_cannot_take_a_path_is_not_a_panic() {
        // A cannot-be-a-base URL has nowhere to put the API path.
        let mail = Url::parse("mailto:someone@example.com").expect("url");

        assert!(endpoint(&mail, OPENAI_PATH).is_none());
    }

    #[test]
    fn a_rejected_search_tool_reads_as_a_refused_search() {
        let refused = failure(
            StatusCode::BAD_REQUEST,
            true,
            r#"{"error":{"message":"tools.1.web_search_20260209: unsupported tool type"}}"#,
        );
        assert!(matches!(refused, AiError::SearchRefused(_)), "{refused:?}");

        // The same refusal without a search offered is an ordinary failure, and
        // a search offered that fails for another reason stays one too.
        let plain = failure(
            StatusCode::BAD_REQUEST,
            false,
            r#"{"error":{"message":"tools.1: unsupported tool type"}}"#,
        );
        assert!(matches!(plain, AiError::Unavailable(_)), "{plain:?}");
        let unrelated = failure(
            StatusCode::BAD_REQUEST,
            true,
            r#"{"error":{"message":"max_tokens is too large"}}"#,
        );
        assert!(
            matches!(unrelated, AiError::Unavailable(_)),
            "{unrelated:?}"
        );
        // Another tool failing is not the search tool failing.
        let other_tool = failure(
            StatusCode::BAD_REQUEST,
            true,
            r#"{"error":{"message":"tools.0: tool_use ids must be unique"}}"#,
        );
        assert!(
            matches!(other_tool, AiError::Unavailable(_)),
            "{other_tool:?}"
        );
    }

    #[test]
    fn a_half_url_gets_the_api_path() {
        let base = Url::parse("https://api.openai.com/v1").expect("url");

        assert_eq!(
            endpoint(&base, OPENAI_PATH).expect("a path").as_str(),
            "https://api.openai.com/v1/chat/completions"
        );
    }
}
