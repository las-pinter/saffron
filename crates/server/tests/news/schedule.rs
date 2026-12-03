//! The tick's cadence, the failure audit, and the retention prune.

use saffron_db::news::{self as stored, NewItem};
use saffron_server::news;
use url::Url;

use crate::support::{calls, failing_feeds, fixture, news_list};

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
async fn a_failed_source_is_audited_as_failed() {
    let mut f = fixture().await;
    let base = failing_feeds().await;
    f.app.state.news = saffron_server::news::NewsSources {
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
