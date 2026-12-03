//! The Nasdaq announcements: the market query, the issuer mapping, the
//! instrument links, and the catch-up after a missed day.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::{
    Router,
    extract::{Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use jiff::Timestamp;
use saffron_core::instrument::InstrumentKind;
use saffron_db::instruments::{self, NewInstrument, NewListing};
use saffron_server::news;
use saffron_server::news::NewsSources;
use serde_json::{Value, json};
use url::Url;

use crate::common::book_steps;
use crate::support::{Fixture, Log, calls, fixture, news_list, queries, record, serve};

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
async fn a_gap_since_the_last_successful_run_is_caught_up() {
    let f = fixture().await;
    // The fixture's clock reads 2026-11-25; the last run reached every market a
    // week earlier, so this tick asks for everything since its own day, which
    // may have been read only in part.
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES ('news.nasdaq_on', '2026-11-18')
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
    )
    .execute(&f.app.state.pool)
    .await
    .expect("the day mark");
    news::tick(&f.app.state).await.expect("tick");

    let asked = queries(&f.log, "nasdaq_from");
    assert_eq!(asked[0], "2026-11-18", "the day of the last successful run");
}

#[tokio::test]
async fn a_full_page_is_read_on_to_the_next_one() {
    let mut f = fixture().await;
    let (base, log) =
        paged_nasdaq(&[(0, nasdaq_page(200, 900)), (200, nasdaq_page(1, 1100))]).await;
    f.app.state.news = NewsSources {
        nasdaq: Url::parse(&format!("{base}/news/query.action")).expect("url"),
        google: Url::parse(&format!("{base}/rss/search")).expect("url"),
    };

    news::tick(&f.app.state).await.expect("tick");

    assert_eq!(queries(&log, "nasdaq_start"), ["0", "200"]);
    assert_eq!(day_mark(&f).await.as_deref(), Some("2026-11-25"));
    assert!(audit_detail(&f).await.contains("\"truncated\":false"));
}

#[tokio::test]
async fn a_page_that_fails_after_an_earlier_one_still_counts_what_it_stored() {
    let mut f = fixture().await;
    let (base, log) = broken_second_page().await;
    f.app.state.news = NewsSources {
        nasdaq: Url::parse(&format!("{base}/news/query.action")).expect("url"),
        google: Url::parse(&format!("{base}/rss/search")).expect("url"),
    };

    let fetched = news::tick(&f.app.state).await.expect("tick");

    assert_eq!(fetched.nasdaq, 1, "the first page's notice is counted");
    assert_eq!(queries(&log, "nasdaq_start"), ["0", "200"]);
    assert!(audit_detail(&f).await.contains("\"ok\":false"));
}

#[tokio::test]
async fn a_window_deeper_than_its_pages_is_given_up() {
    let mut f = fixture().await;
    // Every page is full, so the run stops at its page limit rather than
    // paging through the window for ever.
    let (base, log) = paged_nasdaq(&[(0, nasdaq_page(200, 900))]).await;
    f.app.state.news = NewsSources {
        nasdaq: Url::parse(&format!("{base}/news/query.action")).expect("url"),
        google: Url::parse(&format!("{base}/rss/search")).expect("url"),
    };

    news::tick(&f.app.state).await.expect("tick");

    assert_eq!(calls(&log, "nasdaq_start"), 10, "the page limit holds");
    assert_eq!(
        day_mark(&f).await.as_deref(),
        Some("2026-11-25"),
        "the day still advances, so the next run can catch up"
    );
    assert!(audit_detail(&f).await.contains("\"truncated\":true"));
}

/// The local day the Nasdaq run last wrote, if it wrote one.
async fn day_mark(f: &Fixture) -> Option<String> {
    sqlx::query_scalar("SELECT value FROM settings WHERE key = 'news.nasdaq_on'")
        .fetch_optional(&f.app.state.pool)
        .await
        .expect("the day mark")
}

/// The newest Nasdaq audit detail.
async fn audit_detail(f: &Fixture) -> String {
    sqlx::query_scalar(
        "SELECT detail FROM audit_log WHERE action = 'news.nasdaq' ORDER BY rowid DESC LIMIT 1",
    )
    .fetch_one(&f.app.state.pool)
    .await
    .expect("the audit row")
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

/// A mock whose first Nasdaq page carries one Nokia notice, and whose second
/// page fails.
async fn broken_second_page() -> (String, Log) {
    let log: Log = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route("/news/query.action", get(broken_page))
        .with_state(Arc::clone(&log));
    (serve(app).await, log)
}

async fn broken_page(
    Query(query): Query<HashMap<String, String>>,
    State(log): State<Log>,
) -> Response {
    let start = query.get("start").map_or("", String::as_str);
    record(&log, "nasdaq_start", start);
    if start == "0" {
        let mut items = vec![json!({
            "disclosureId": 900,
            "headline": "Nokia Oyj: Quarterly Trading Report 2026 Q3",
            "market": "NASDAQ OMX Helsinki Oy",
            "cnsCategory": "Company announcement",
            "published": "2026-11-25 08:00:00",
            "messageUrl": "https://example.test/notice/900",
        })];
        for index in 1..200 {
            items.push(json!({
                "disclosureId": 900 + index,
                "headline": format!("LISTING OF DERIVATIVE {index}"),
                "market": "NASDAQ OMX Helsinki Oy",
                "cnsCategory": "Derivative listing",
                "published": "2026-11-25 09:00:00",
                "messageUrl": format!("https://example.test/notice/{index}"),
            }));
        }
        let body = json!({ "count": 400, "results": { "item": items } }).to_string();
        return (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            body,
        )
            .into_response();
    }
    (StatusCode::INTERNAL_SERVER_ERROR, "the feed is down").into_response()
}
