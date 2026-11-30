//! News ingestion: the two feeds, the mapping, the dedupe, the schedule, and the
//! read endpoint.

mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use axum::{
    Router,
    extract::{Query, State},
    http::{StatusCode, header},
    response::IntoResponse,
    routing::get,
};
use common::{TestApp, book_steps, portfolio_steps::portfolio};
use jiff::Timestamp;
use saffron_core::instrument::InstrumentKind;
use saffron_db::{
    instruments::{self, NewInstrument, NewListing},
    news::{self as stored, NewItem},
};
use saffron_server::news::{self, NewsSources};
use serde_json::{Value, json};
use url::Url;

/// What the mock feeds were asked, in order: the path and its query.
type Log = Arc<Mutex<Vec<(String, String)>>>;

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

fn record(log: &Log, kind: &str, detail: &str) {
    log.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((kind.to_owned(), detail.to_owned()));
}

fn calls(log: &Log, kind: &str) -> usize {
    log.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|(seen, _)| seen == kind)
        .count()
}

fn queries(log: &Log, kind: &str) -> Vec<String> {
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

/// A mock whose every feed answers 500.
async fn failing_feeds() -> String {
    let app = Router::new()
        .route("/news/query.action", get(down))
        .route("/rss/search", get(down));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind the mock");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{address}")
}

async fn mock_feeds() -> (String, Log) {
    let log: Log = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route("/news/query.action", get(nasdaq_feed))
        .route("/rss/search", get(google_feed))
        .with_state(Arc::clone(&log));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind the mock");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{address}"), log)
}

struct Fixture {
    app: TestApp,
    log: Log,
    cookie: String,
    portfolio: Value,
    account: i64,
    nokia: i64,
}

/// A portfolio holding ten Nokias on Helsinki, with the feeds mocked.
async fn fixture() -> Fixture {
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

async fn news_list(f: &Fixture) -> Vec<Value> {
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

#[tokio::test]
async fn a_tick_stores_the_company_releases_of_a_held_instrument() {
    let f = fixture().await;

    let fetched = news::tick(&f.app.state).await.expect("tick");

    assert_eq!(fetched.nasdaq, 1, "the Nokia release is stored");
    assert_eq!(fetched.google, 1, "only the distinct Google story is new");
    let listed = news_list(&f).await;
    let titles: Vec<&str> = listed
        .iter()
        .filter_map(|item| item["title"].as_str())
        .collect();
    assert_eq!(
        titles,
        [
            "Nokia wins an AI network deal",
            "Nokia Oyj: Quarterly Trading Report 2026 Q3"
        ]
    );
    let release = &listed[1];
    assert_eq!(release["source"], json!("nasdaq"));
    assert_eq!(release["category"], json!("Company announcement"));
    assert_eq!(release["instruments"][0]["id"], json!(f.nokia));
    assert_eq!(release["instruments"][0]["name"], json!("Nokia"));
}

#[tokio::test]
async fn the_list_can_be_scoped_to_one_instrument() {
    let f = fixture().await;
    news::tick(&f.app.state).await.expect("tick");

    let scoped = f
        .app
        .get(&format!(
            "/api/portfolios/{}/news?instrument_id={}",
            f.portfolio.as_i64().expect("portfolio id"),
            f.nokia
        ))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(scoped.status, StatusCode::OK, "{:?}", scoped.json());
    assert_eq!(
        scoped.json().as_array().expect("a list").len(),
        2,
        "the held instrument's items are listed"
    );
    let stranger = f
        .app
        .get(&format!(
            "/api/portfolios/{}/news?instrument_id=9999",
            f.portfolio.as_i64().expect("portfolio id")
        ))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(stranger.json(), json!([]), "an unheld instrument has none");
}

#[tokio::test]
async fn a_notice_links_every_held_instrument_it_names() {
    let f = fixture().await;
    let other = instruments::create(
        &f.app.state.pool,
        NewInstrument {
            kind: InstrumentKind::Stock,
            name: "Nokia Oyj",
            isin: None,
            currency: "EUR",
        },
        NewListing {
            provider: "yahoo",
            symbol: "NOKIAX.HE",
            exchange: Some("Helsinki"),
            currency: "EUR",
            timezone: Some("Europe/Helsinki"),
        },
        "2026-11-20T09:00:00Z".parse::<Timestamp>().expect("time"),
    )
    .await
    .expect("the second instrument");
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        book_steps::deposit(f.account, "2026-11-20", "400"),
    )
    .await;
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({
            "account_id": f.account, "instrument_id": other, "kind": "buy",
            "date": "2026-11-20", "quantity": "5", "price": "50",
        }),
    )
    .await;
    // Only the announcements run, so they are the only source of the links.
    let reply = f
        .app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "news_google": false }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());

    news::tick(&f.app.state).await.expect("tick");

    let listed = news_list(&f).await;
    let report = listed
        .iter()
        .find(|item| {
            item["title"]
                .as_str()
                .is_some_and(|title| title.contains("Quarterly Trading Report"))
        })
        .expect("the release");
    let mut linked: Vec<i64> = report["instruments"]
        .as_array()
        .expect("links")
        .iter()
        .map(|link| link["id"].as_i64().expect("an id"))
        .collect();
    linked.sort_unstable();
    let mut expected = [f.nokia, other];
    expected.sort_unstable();
    assert_eq!(linked, expected);
}

#[tokio::test]
async fn the_query_asks_for_the_exact_name() {
    let f = fixture().await;

    news::tick(&f.app.state).await.expect("tick");

    assert_eq!(queries(&f.log, "google"), vec!["\"Nokia\""]);
}

#[tokio::test]
async fn a_failed_source_is_audited_as_failed() {
    let mut f = fixture().await;
    let base = failing_feeds().await;
    f.app.state.news = NewsSources {
        nasdaq: Url::parse(&format!("{base}/news/query.action")).expect("url"),
        google: Url::parse(&format!("{base}/rss/search")).expect("url"),
    };

    let fetched = news::tick(&f.app.state).await.expect("tick");

    assert_eq!(fetched.nasdaq, 0);
    assert_eq!(fetched.google, 0);
    let detail: String = sqlx::query_scalar(
        "SELECT detail FROM audit_log WHERE action = 'news.nasdaq' ORDER BY rowid DESC LIMIT 1",
    )
    .fetch_one(&f.app.state.pool)
    .await
    .expect("the audit row");
    assert!(detail.contains("\"ok\":false"), "{detail}");
}

#[tokio::test]
async fn the_same_story_from_two_sources_is_stored_once() {
    let f = fixture().await;
    news::tick(&f.app.state).await.expect("tick");

    let listed = news_list(&f).await;
    let reports = listed
        .iter()
        .filter(|item| {
            item["title"]
                .as_str()
                .is_some_and(|title| title.contains("Quarterly Trading Report"))
        })
        .count();

    assert_eq!(reports, 1);
}

#[tokio::test]
async fn a_notice_for_another_market_or_company_is_not_stored() {
    let f = fixture().await;
    news::tick(&f.app.state).await.expect("tick");

    let titles: Vec<String> = news_list(&f)
        .await
        .iter()
        .filter_map(|item| item["title"].as_str().map(str::to_owned))
        .collect();

    assert!(!titles.iter().any(|title| title.contains("Nokian Tyres")));
    assert!(!titles.iter().any(|title| title.contains("Directed issue")));
    assert!(!titles.iter().any(|title| title.contains("MINI FUTURES")));
}

#[tokio::test]
async fn a_second_tick_within_the_hour_fetches_nothing() {
    let f = fixture().await;
    news::tick(&f.app.state).await.expect("first tick");

    let again = news::tick(&f.app.state).await.expect("second tick");

    assert_eq!(again, news::Fetched::default());
    assert_eq!(calls(&f.log, "nasdaq"), 1);
    assert_eq!(calls(&f.log, "google"), 1);
}

#[tokio::test]
async fn a_disabled_source_is_not_fetched() {
    let f = fixture().await;
    let reply = f
        .app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "news_google": false }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(reply.json()["news"]["google"], json!(false));

    let fetched = news::tick(&f.app.state).await.expect("tick");

    assert_eq!(fetched.google, 0);
    assert_eq!(calls(&f.log, "google"), 0);
    assert_eq!(fetched.nasdaq, 1);
}

#[tokio::test]
async fn news_older_than_ninety_days_is_pruned() {
    let f = fixture().await;
    let (id, _) = stored::store(
        &f.app.state.pool,
        &NewItem {
            source: "nasdaq".to_owned(),
            source_id: None,
            url: "https://example.test/old".to_owned(),
            title: "Nokia Oyj: An old notice".to_owned(),
            summary: None,
            category: None,
            publisher: None,
            published_at: "2026-06-01T08:00:00Z".to_owned(),
            published_day: "2026-06-01".to_owned(),
        },
        "2026-06-01T09:00:00Z",
    )
    .await
    .expect("store");
    stored::link(&f.app.state.pool, id, f.nokia)
        .await
        .expect("link");

    let fetched = news::tick(&f.app.state).await.expect("tick");

    assert_eq!(fetched.pruned, 1);
    let titles: Vec<String> = news_list(&f)
        .await
        .iter()
        .filter_map(|item| item["title"].as_str().map(str::to_owned))
        .collect();
    assert!(!titles.iter().any(|title| title.contains("old notice")));
}
