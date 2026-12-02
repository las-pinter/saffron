//! The fixture the news tests share: two mock feeds answering the Nasdaq and
//! Google shapes, and a portfolio holding ten Nokias on Helsinki.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use axum::{
    Router,
    extract::{Query, State},
    http::{StatusCode, header},
    response::IntoResponse,
    routing::get,
};
use jiff::Timestamp;
use saffron_core::instrument::InstrumentKind;
use saffron_db::instruments::{self, NewInstrument, NewListing};
use saffron_server::news::NewsSources;
use serde_json::{Value, json};
use url::Url;

use crate::common::{TestApp, book_steps, portfolio_steps::portfolio};

/// What the mock feeds were asked, in order: the path and its query.
pub(crate) type Log = Arc<Mutex<Vec<(String, String)>>>;

const NASDAQ: &str = r#"{"count": 4, "results": {"item": [
  {"disclosureId": 77, "headline": "Nokia Oyj: Quarterly Trading Report 2026 Q3",
   "market": "NASDAQ OMX Helsinki Oy", "cnsCategory": "Company announcement",
   "published": "2026-11-25 08:00:00", "messageUrl": "https://example.test/notice/77"},
  {"disclosureId": 78, "headline": "Nokian Tyres Oyj: Raises its outlook",
   "market": "NASDAQ OMX Helsinki Oy", "cnsCategory": "Company announcement",
   "published": "2026-11-25 08:30:00", "messageUrl": "https://example.test/notice/78"},
  {"disclosureId": 79, "headline": "Nokia Oyj: Directed issue",
   "market": "Oslo Børs", "cnsCategory": "Company announcement",
   "published": "2026-11-25 09:00:00", "messageUrl": "https://example.test/notice/79"},
  {"disclosureId": 80, "headline": "LISTING OF MINI FUTURES ISSUED BY J.P. MORGAN SE",
   "market": "NASDAQ OMX Helsinki Oy", "cnsCategory": "Derivative listing",
   "published": "2026-11-25 09:30:00", "messageUrl": "https://example.test/notice/80"}
]}}"#;

const GOOGLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0"><channel><title>"Nokia" - Google News</title>
<item><title>Nokia Oyj: Quarterly Trading Report 2026 Q3 - Reuters</title>
  <link>https://example.test/google/1</link><guid>g1</guid>
  <pubDate>Wed, 25 Nov 2026 09:00:00 GMT</pubDate>
  <source url="https://reuters.test">Reuters</source>
  <description><![CDATA[<a href="https://example.test/google/1">Nokia Oyj: Quarterly Trading Report 2026 Q3</a>]]></description></item>
<item><title>Nokia wins an AI network deal - Reuters</title>
  <link>https://example.test/google/2</link><guid>g2</guid>
  <pubDate>Wed, 25 Nov 2026 10:30:00 GMT</pubDate>
  <source url="https://reuters.test">Reuters</source>
  <description><![CDATA[<a href="https://example.test/google/2">Nokia wins an AI network deal</a>]]></description></item>
<item><title>Nokian Tyres raises its outlook - Reuters</title>
  <link>https://example.test/google/3</link><guid>g3</guid>
  <pubDate>Wed, 25 Nov 2026 11:00:00 GMT</pubDate>
  <source url="https://reuters.test">Reuters</source></item>
<item><title>Nokia: a feed item with no date</title>
  <link>https://example.test/google/4</link><guid>g4</guid></item>
</channel></rss>"#;

async fn nasdaq_feed(
    query: Query<HashMap<String, String>>,
    State(log): State<Log>,
) -> impl IntoResponse {
    let market = query.get("market").cloned().unwrap_or_default();
    record(&log, "nasdaq", &market);
    record(
        &log,
        "nasdaq_from",
        query.get("fromDate").map_or("", String::as_str),
    );
    record(
        &log,
        "nasdaq_start",
        query.get("start").map_or("", String::as_str),
    );
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        NASDAQ,
    )
}

async fn google_feed(
    query: Query<HashMap<String, String>>,
    State(log): State<Log>,
) -> impl IntoResponse {
    let q = query.get("q").cloned().unwrap_or_default();
    record(&log, "google", &q);
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/rss+xml")],
        GOOGLE,
    )
}

pub(crate) fn record(log: &Log, kind: &str, detail: &str) {
    log.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((kind.to_owned(), detail.to_owned()));
}

pub(crate) fn calls(log: &Log, kind: &str) -> usize {
    log.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|(seen, _)| seen == kind)
        .count()
}

pub(crate) fn queries(log: &Log, kind: &str) -> Vec<String> {
    log.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|(seen, _)| seen == kind)
        .map(|(_, detail)| detail.clone())
        .collect()
}

async fn down() -> impl IntoResponse {
    (StatusCode::INTERNAL_SERVER_ERROR, "the feed is down")
}

/// Serves `app` on a loopback port and returns its base URL.
async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind the mock");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{address}")
}

/// A mock whose every feed answers 500.
pub(crate) async fn failing_feeds() -> String {
    let app = Router::new()
        .route("/news/query.action", get(down))
        .route("/rss/search", get(down));
    serve(app).await
}

/// A page of the mock feed: the `start` offset it answers, and its body.
type Page = (usize, String);

/// What the paged mock carries: its pages and the log it records to.
#[derive(Clone)]
struct PagedFeeds {
    pages: Arc<Vec<Page>>,
    log: Log,
}

async fn paged_feed(
    query: Query<HashMap<String, String>>,
    State(feeds): State<PagedFeeds>,
) -> impl IntoResponse {
    let start: usize = query
        .get("start")
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    record(
        &feeds.log,
        "nasdaq",
        query.get("market").map_or("", String::as_str),
    );
    record(&feeds.log, "nasdaq_start", &start.to_string());
    let body = feeds
        .pages
        .iter()
        .rev()
        .find(|(threshold, _)| *threshold <= start)
        .map(|(_, body)| body.clone())
        .unwrap_or_default();
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        body,
    )
}

/// A mock Nasdaq feed that answers `pages` by their `start` offset: a request
/// gets the body of the last page whose offset is at or below its own.
pub(crate) async fn paged_nasdaq(pages: &[Page]) -> (String, Log) {
    let log: Log = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route("/news/query.action", get(paged_feed))
        .with_state(PagedFeeds {
            pages: Arc::new(pages.to_vec()),
            log: Arc::clone(&log),
        });
    (serve(app).await, log)
}

/// A Nasdaq reply of `count` notices that match no held instrument.
pub(crate) fn nasdaq_page(count: usize, first_id: i64) -> String {
    let items: Vec<Value> = (0..count)
        .map(|index| {
            let id = first_id + i64::try_from(index).unwrap_or(0);
            json!({
                "disclosureId": id,
                "headline": format!("LISTING OF DERIVATIVE {id}"),
                "market": "NASDAQ OMX Helsinki Oy",
                "cnsCategory": "Derivative listing",
                "published": "2026-11-25 09:00:00",
                "messageUrl": format!("https://example.test/notice/{id}"),
            })
        })
        .collect();
    json!({ "count": count, "results": { "item": items } }).to_string()
}

pub(crate) async fn mock_feeds() -> (String, Log) {
    let log: Log = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route("/news/query.action", get(nasdaq_feed))
        .route("/rss/search", get(google_feed))
        .with_state(Arc::clone(&log));
    (serve(app).await, log)
}

pub(crate) struct Fixture {
    pub app: TestApp,
    pub log: Log,
    pub cookie: String,
    pub portfolio: Value,
    pub account: i64,
    pub nokia: i64,
}

/// A portfolio holding ten Nokias on Helsinki, with the feeds mocked.
pub(crate) async fn fixture() -> Fixture {
    let mut app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let (base, log) = mock_feeds().await;
    app.state.news = NewsSources {
        nasdaq: Url::parse(&format!("{base}/news/query.action")).expect("url"),
        google: Url::parse(&format!("{base}/rss/search")).expect("url"),
    };
    let portfolio = portfolio(&app, &cookie, "Home").await;
    let account = book_steps::account(
        &app,
        &cookie,
        &portfolio,
        json!({ "name": "Book", "kind": "book_entry", "currency": "EUR" }),
    )
    .await;
    let nokia = instruments::create(
        &app.state.pool,
        NewInstrument {
            kind: InstrumentKind::Stock,
            name: "Nokia",
            isin: None,
            currency: "EUR",
        },
        NewListing {
            provider: "yahoo",
            symbol: "NOKIA.HE",
            exchange: Some("Helsinki"),
            currency: "EUR",
            timezone: Some("Europe/Helsinki"),
        },
        "2026-11-20T09:00:00Z".parse::<Timestamp>().expect("time"),
    )
    .await
    .expect("the instrument");
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        book_steps::deposit(account, "2026-11-20", "500"),
    )
    .await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        json!({
            "account_id": account, "instrument_id": nokia, "kind": "buy",
            "date": "2026-11-20", "quantity": "10", "price": "50",
        }),
    )
    .await;
    Fixture {
        app,
        log,
        cookie,
        portfolio,
        account,
        nokia,
    }
}

pub(crate) async fn news_list(f: &Fixture) -> Vec<Value> {
    let reply = f
        .app
        .get(&format!(
            "/api/portfolios/{}/news",
            f.portfolio.as_i64().expect("portfolio id")
        ))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json().as_array().expect("news are a list").clone()
}
