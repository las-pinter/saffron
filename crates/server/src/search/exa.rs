//! The Exa search client: one bounded web search reduced to cited hits.
//!
//! The client sends only the model's own query. A page's text comes back as
//! untrusted data for the prompt; the client keeps no raw body.

use std::time::Duration;

use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::json;
use url::Url;

/// Where the live endpoint is.
pub const LIVE_URL: &str = "https://api.exa.ai";
/// The most hits one search returns.
pub const MAX_RESULTS: usize = 5;
/// The most characters of a page one hit keeps.
pub const MAX_EXCERPT_CHARS: usize = 800;
/// The longest query one search accepts.
pub const MAX_QUERY_CHARS: usize = 400;
/// How much of Exa's error text reaches the caller.
const ERROR_CHARS: usize = 200;
const TIMEOUT: Duration = Duration::from_secs(10);

/// One page a search found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchHit {
    /// The page's title, or its URL when it has none.
    pub title: String,
    /// The page's address.
    pub url: String,
    /// The provider's publication date, when it named one.
    pub published: Option<String>,
    /// The start of the page's text.
    pub text: String,
}

/// Why a search failed.
#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    /// No key is configured.
    #[error("the Exa search key is not set")]
    NotConfigured,
    /// The query is empty or longer than [`MAX_QUERY_CHARS`].
    #[error("the search query is not usable: {0}")]
    BadQuery(String),
    /// Exa refused the key or the request.
    #[error("Exa refused the search: {0}")]
    Refused(String),
    /// Exa asked to be left alone for a while.
    #[error("Exa is rate limited; try again later")]
    RateLimited,
    /// Exa could not be reached.
    #[error("Exa could not be reached: {0}")]
    Unavailable(String),
    /// The answer was not the shape the API documents.
    #[error("Exa answered something unreadable: {0}")]
    BadResponse(String),
}

/// An Exa client. The key stays out of [`Debug`].
#[derive(Clone)]
pub struct Exa {
    http: reqwest::Client,
    base: Url,
    key: String,
}

// The key is hidden on purpose, so it never reaches a log or a trace.
#[allow(clippy::missing_fields_in_debug)]
impl std::fmt::Debug for Exa {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Exa")
            .field("base", &self.base)
            .field("key", &"<set>")
            .finish()
    }
}

impl Exa {
    /// A client for the live endpoint.
    pub fn live(key: &str) -> Result<Self, SearchError> {
        Self::new(LIVE_URL, key)
    }

    /// A client for the endpoint at `base`.
    pub fn new(base: &str, key: &str) -> Result<Self, SearchError> {
        let key = key.trim();
        if key.is_empty() {
            return Err(SearchError::NotConfigured);
        }
        // reqwest is built without a TLS provider so that aws-lc stays out of the
        // build; ring is installed here. A second install fails harmlessly.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let base = Url::parse(base)
            .map_err(|error| SearchError::Unavailable(format!("bad Exa URL {base}: {error}")))?;
        // `endpoint` appends a path segment, which an address without one
        // cannot take; refusing here keeps the client from panicking.
        if !matches!(base.scheme(), "http" | "https") || base.host().is_none() {
            return Err(SearchError::Unavailable(format!(
                "the Exa URL {base} is not an http or https address with a host"
            )));
        }
        let http = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .build()
            .map_err(|error| SearchError::Unavailable(error.to_string()))?;
        Ok(Self {
            http,
            base,
            key: key.to_owned(),
        })
    }

    /// Searches the web for `query`.
    pub async fn search(&self, query: &str) -> Result<Vec<SearchHit>, SearchError> {
        let query = query.trim();
        if query.is_empty() || query.chars().count() > MAX_QUERY_CHARS {
            return Err(SearchError::BadQuery(format!(
                "one to {MAX_QUERY_CHARS} characters are expected"
            )));
        }
        let url = self.endpoint();
        let body = json!({
            "query": query,
            "numResults": MAX_RESULTS,
            "contents": { "text": { "maxCharacters": MAX_EXCERPT_CHARS } },
        });
        let response = self
            .http
            .post(url)
            .bearer_auth(&self.key)
            .json(&body)
            .send()
            .await
            .map_err(|error| SearchError::Unavailable(error.without_url().to_string()))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|error| SearchError::Unavailable(error.without_url().to_string()))?;
        if !status.is_success() {
            return Err(failure(status, &text));
        }
        let answer: Answer = serde_json::from_str(&text)
            .map_err(|error| SearchError::BadResponse(error.to_string()))?;
        Ok(answer
            .results
            .into_iter()
            .take(MAX_RESULTS)
            .filter_map(hit)
            .collect())
    }

    /// The base URL with the search path appended.
    fn endpoint(&self) -> Url {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .expect("an http URL has path segments")
            .pop_if_empty()
            .extend(["search"]);
        url
    }
}

/// One hit, when it names an http or https page.
fn hit(item: Item) -> Option<SearchHit> {
    let url = item.url.filter(|url| web_url(url))?;
    Some(SearchHit {
        title: item
            .title
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| url.clone()),
        url,
        published: item.published,
        text: truncate(&item.text.unwrap_or_default(), MAX_EXCERPT_CHARS),
    })
}

/// Whether `text` is an http or https URL; untrusted text must not become a
/// `javascript:` link in an answer.
fn web_url(text: &str) -> bool {
    Url::parse(text).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
}

/// The first `max` characters of `text`.
fn truncate(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => text[..end].to_owned(),
        None => text.to_owned(),
    }
}

/// The error a failed status stands for, with Exa's own message.
fn failure(status: StatusCode, body: &str) -> SearchError {
    let message = message(body);
    match status {
        StatusCode::TOO_MANY_REQUESTS => SearchError::RateLimited,
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => SearchError::Refused(message),
        status if status.is_client_error() => SearchError::Refused(message),
        _ => SearchError::Unavailable(format!("HTTP {status}: {message}")),
    }
}

/// Exa's error message, or the start of the body when it carries none.
fn message(body: &str) -> String {
    let parsed: Option<serde_json::Value> = serde_json::from_str(body).ok();
    let text = parsed
        .as_ref()
        .and_then(|value| value.pointer("/error/message"))
        .or_else(|| parsed.as_ref().and_then(|value| value.get("error")))
        .or_else(|| parsed.as_ref().and_then(|value| value.get("message")))
        .and_then(serde_json::Value::as_str)
        .unwrap_or(body);
    let text = text.trim();
    match text.char_indices().nth(ERROR_CHARS) {
        Some((end, _)) => text[..end].to_owned(),
        None => text.to_owned(),
    }
}

#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    results: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default, rename = "publishedDate")]
    published: Option<String>,
    #[serde(default)]
    text: Option<String>,
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::{
        Router,
        extract::State,
        http::{HeaderMap, StatusCode, header},
        response::IntoResponse,
        routing::post,
    };
    use tokio::{net::TcpListener, task::JoinHandle};

    use super::*;

    #[derive(Default)]
    struct Seen {
        auth: Option<String>,
        body: String,
    }

    struct Capture {
        status: u16,
        body: String,
        seen: Mutex<Vec<Seen>>,
    }

    impl Capture {
        fn answering(status: u16, body: impl Into<String>) -> Arc<Self> {
            Arc::new(Self {
                status,
                body: body.into(),
                seen: Mutex::new(Vec::new()),
            })
        }

        fn requests(&self) -> Vec<Seen> {
            std::mem::take(&mut *self.seen.lock().expect("capture"))
        }
    }

    async fn search(
        State(capture): State<Arc<Capture>>,
        headers: HeaderMap,
        body: String,
    ) -> impl IntoResponse {
        let auth = headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        capture
            .seen
            .lock()
            .expect("capture")
            .push(Seen { auth, body });
        (
            StatusCode::from_u16(capture.status).expect("a status"),
            capture.body.clone(),
        )
    }

    async fn serve(capture: Arc<Capture>) -> (String, JoinHandle<()>) {
        let app = Router::new()
            .route("/search", post(search))
            .with_state(capture);
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("address");
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });
        (format!("http://{addr}"), task)
    }

    fn answer(results: &[serde_json::Value]) -> String {
        json!({ "results": results }).to_string()
    }

    #[tokio::test]
    async fn a_search_is_bounded_and_returns_its_hits() {
        let long = "x".repeat(MAX_EXCERPT_CHARS + 100);
        let results: Vec<serde_json::Value> = (0..MAX_RESULTS + 2)
            .map(|index| {
                json!({
                    "title": format!("Story {index}"),
                    "url": format!("https://example.test/{index}"),
                    "publishedDate": "2026-12-05",
                    "text": long,
                })
            })
            .collect();
        let capture = Capture::answering(200, answer(&results));
        let (base, server) = serve(Arc::clone(&capture)).await;
        let exa = Exa::new(&base, " key-1 ").expect("client");

        let hits = exa.search(" nokia dividend ").await.expect("hits");
        server.abort();

        assert_eq!(hits.len(), MAX_RESULTS);
        assert_eq!(hits[0].title, "Story 0");
        assert_eq!(hits[0].url, "https://example.test/0");
        assert_eq!(hits[0].published.as_deref(), Some("2026-12-05"));
        assert_eq!(hits[0].text.chars().count(), MAX_EXCERPT_CHARS);
        let seen = capture.requests();
        assert_eq!(seen[0].auth.as_deref(), Some("Bearer key-1"));
        let sent: serde_json::Value = serde_json::from_str(&seen[0].body).expect("json");
        assert_eq!(sent["query"], json!("nokia dividend"));
        assert_eq!(sent["numResults"], json!(MAX_RESULTS));
        assert_eq!(
            sent["contents"]["text"]["maxCharacters"],
            json!(MAX_EXCERPT_CHARS)
        );
    }

    #[test]
    fn a_search_without_a_key_is_not_configured() {
        assert!(matches!(
            Exa::new(LIVE_URL, "  "),
            Err(SearchError::NotConfigured)
        ));
    }

    #[test]
    fn a_base_that_cannot_take_a_path_is_refused() {
        assert!(matches!(
            Exa::new("mailto:nobody@example.test", "key"),
            Err(SearchError::Unavailable(_))
        ));
        assert!(matches!(
            Exa::new("file:///tmp", "key"),
            Err(SearchError::Unavailable(_))
        ));
    }

    #[tokio::test]
    async fn a_blank_or_over_long_query_is_refused() {
        let capture = Capture::answering(200, answer(&[]));
        let (base, server) = serve(Arc::clone(&capture)).await;
        let exa = Exa::new(&base, "key").expect("client");
        let long = "q".repeat(MAX_QUERY_CHARS + 1);

        let blank = exa.search("   ").await;
        let over = exa.search(&long).await;
        server.abort();

        assert!(matches!(blank, Err(SearchError::BadQuery(_))), "{blank:?}");
        assert!(matches!(over, Err(SearchError::BadQuery(_))), "{over:?}");
        assert!(capture.requests().is_empty(), "nothing is sent");
    }

    #[tokio::test]
    async fn a_refused_key_is_named() {
        let capture = Capture::answering(401, r#"{"error":"bad key"}"#);
        let (base, server) = serve(capture).await;
        let exa = Exa::new(&base, "key").expect("client");

        let error = exa.search("nokia").await.expect_err("refused");
        server.abort();

        assert!(
            matches!(&error, SearchError::Refused(text) if text == "bad key"),
            "{error}"
        );
    }

    #[tokio::test]
    async fn a_rate_limited_answer_is_named() {
        let capture = Capture::answering(429, "{}");
        let (base, server) = serve(capture).await;
        let exa = Exa::new(&base, "key").expect("client");

        let error = exa.search("nokia").await.expect_err("limited");
        server.abort();

        assert!(matches!(error, SearchError::RateLimited), "{error}");
    }

    #[tokio::test]
    async fn a_malformed_body_is_refused() {
        let capture = Capture::answering(200, r#"{"results":"no"}"#);
        let (base, server) = serve(capture).await;
        let exa = Exa::new(&base, "key").expect("client");

        let error = exa.search("nokia").await.expect_err("malformed");
        server.abort();

        assert!(matches!(error, SearchError::BadResponse(_)), "{error}");
    }

    #[test]
    fn a_non_http_hit_is_dropped() {
        let scripted = json!({
            "results": [
                { "title": "Script", "url": "javascript:alert(1)", "text": "x" },
                { "title": "Local", "url": "file:///etc/passwd", "text": "x" },
                { "title": "Page", "url": "https://example.test/page", "text": "x" },
            ],
        });

        let parsed: Answer = serde_json::from_value(scripted).expect("an answer");
        let hits: Vec<SearchHit> = parsed.results.into_iter().filter_map(hit).collect();

        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].url, "https://example.test/page");
    }

    #[test]
    fn the_key_stays_out_of_debug() {
        let exa = Exa::new(LIVE_URL, "secret-key").expect("client");

        assert!(!format!("{exa:?}").contains("secret-key"));
    }
}
