//! The Google News feed: the exact-phrase query, the dedupe against the
//! announcements, and its switch.

use axum::http::StatusCode;
use saffron_server::news;
use serde_json::json;

use crate::support::{calls, fixture, news_list, queries};

#[tokio::test]
async fn the_query_asks_for_the_exact_name() {
    let f = fixture().await;

    news::tick(&f.app.state).await.expect("tick");

    assert_eq!(queries(&f.log, "google"), vec!["\"Nokia\""]);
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
