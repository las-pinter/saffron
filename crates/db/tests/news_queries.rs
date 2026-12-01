//! News storage: the dedupe key, instrument links, reads, and pruning.

use jiff::Timestamp;
use saffron_core::instrument::InstrumentKind;
use saffron_db::{
    instruments::{self, NewInstrument, NewListing},
    news::{self, NewItem},
    open_in_memory,
};
use sqlx::SqlitePool;

fn now() -> Timestamp {
    "2026-11-29T10:00:00Z".parse().expect("timestamp")
}

async fn db() -> SqlitePool {
    open_in_memory().await.expect("in-memory database")
}

async fn instrument(pool: &SqlitePool, name: &str, symbol: &str) -> i64 {
    instruments::create(
        pool,
        NewInstrument {
            kind: InstrumentKind::Stock,
            name,
            isin: None,
            currency: "EUR",
        },
        NewListing {
            provider: "yahoo",
            symbol,
            exchange: Some("Helsinki"),
            currency: "EUR",
            timezone: Some("Europe/Helsinki"),
        },
        now(),
    )
    .await
    .expect("create the instrument")
}

fn item(title: &str, published_at: &str, published_day: &str) -> NewItem {
    NewItem {
        source: "nasdaq".to_owned(),
        source_id: Some("1480002".to_owned()),
        url: "https://view.news.eu.nasdaq.com/view?id=1".to_owned(),
        title: title.to_owned(),
        summary: Some("The notice in short.".to_owned()),
        category: Some("Company announcement".to_owned()),
        publisher: None,
        published_at: published_at.to_owned(),
        published_day: published_day.to_owned(),
    }
}

#[test]
fn the_title_key_keeps_letters_digits_and_single_spaces() {
    assert_eq!(
        news::title_key("NOKIA OYJ: Directed  issue — Q3!"),
        "nokia oyj directed issue q3"
    );
    assert_eq!(news::title_key("  "), "");
}

#[tokio::test]
async fn the_same_story_on_the_same_day_is_stored_once() {
    let pool = db().await;
    let first = item(
        "Nokia Oyj: Quarterly Trading Report 2026 Q3",
        "2026-10-02T20:00:00Z",
        "2026-10-02",
    );

    let (id, stored) = news::store(&pool, &first, "2026-10-02T21:00:00Z")
        .await
        .expect("store");
    let (again, stored_again) = news::store(&pool, &first, "2026-10-02T22:00:00Z")
        .await
        .expect("store again");

    assert!(stored);
    assert!(!stored_again);
    assert_eq!(id, again);
}

#[tokio::test]
async fn the_same_title_on_another_day_is_a_new_story() {
    let pool = db().await;

    let (first, _) = news::store(
        &pool,
        &item(
            "Nokia Oyj: Directed issue",
            "2026-11-01T08:00:00Z",
            "2026-11-01",
        ),
        "2026-11-01T09:00:00Z",
    )
    .await
    .expect("store");
    let (second, stored) = news::store(
        &pool,
        &item(
            "Nokia Oyj: Directed issue",
            "2026-11-02T08:00:00Z",
            "2026-11-02",
        ),
        "2026-11-02T09:00:00Z",
    )
    .await
    .expect("store");

    assert!(stored);
    assert_ne!(first, second);
}

#[tokio::test]
async fn an_item_lists_every_instrument_linked_to_it() {
    let pool = db().await;
    let nokia = instrument(&pool, "Nokia", "NOKIA.HE").await;
    let ericsson = instrument(&pool, "Ericsson", "ERIC-B.ST").await;
    let (id, _) = news::store(
        &pool,
        &item(
            "Nokia and Ericsson win a deal",
            "2026-11-01T08:00:00Z",
            "2026-11-01",
        ),
        "2026-11-01T09:00:00Z",
    )
    .await
    .expect("store");

    news::link(&pool, id, nokia).await.expect("link");
    news::link(&pool, id, ericsson).await.expect("link");
    news::link(&pool, id, nokia).await.expect("link twice");

    let listed = news::for_instruments(&pool, &[nokia, ericsson], 10)
        .await
        .expect("read");
    assert_eq!(listed.len(), 1);
    let (stored, linked) = &listed[0];
    assert_eq!(stored.id, id);
    assert_eq!(linked.len(), 2);
}

#[tokio::test]
async fn the_read_names_only_the_asked_for_instruments() {
    let pool = db().await;
    let nokia = instrument(&pool, "Nokia", "NOKIA.HE").await;
    let ericsson = instrument(&pool, "Ericsson", "ERIC-B.ST").await;
    let (id, _) = news::store(
        &pool,
        &item(
            "Nokia and Ericsson win a deal",
            "2026-11-01T08:00:00Z",
            "2026-11-01",
        ),
        "2026-11-01T09:00:00Z",
    )
    .await
    .expect("store");
    news::link(&pool, id, nokia).await.expect("link");
    news::link(&pool, id, ericsson).await.expect("link");

    let listed = news::for_instruments(&pool, &[nokia], 10)
        .await
        .expect("read");

    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].1.len(), 1);
    assert_eq!(listed[0].1[0].1, "Nokia");
}

#[tokio::test]
async fn the_read_lists_the_newest_items_first() {
    let pool = db().await;
    let nokia = instrument(&pool, "Nokia", "NOKIA.HE").await;
    for (title, at) in [
        ("Older", "2026-10-01T08:00:00Z"),
        ("Newer", "2026-11-01T08:00:00Z"),
    ] {
        let (id, _) = news::store(&pool, &item(title, at, &at[..10]), "2026-11-29T09:00:00Z")
            .await
            .expect("store");
        news::link(&pool, id, nokia).await.expect("link");
    }

    let listed = news::for_instruments(&pool, &[nokia], 10)
        .await
        .expect("read");

    assert_eq!(
        listed
            .iter()
            .map(|(stored, _)| stored.title.as_str())
            .collect::<Vec<_>>(),
        ["Newer", "Older"]
    );
}

#[tokio::test]
async fn the_read_stops_at_the_limit() {
    let pool = db().await;
    let nokia = instrument(&pool, "Nokia", "NOKIA.HE").await;
    for (title, at) in [
        ("Oldest", "2026-10-01T08:00:00Z"),
        ("Middle", "2026-10-15T08:00:00Z"),
        ("Newest", "2026-11-01T08:00:00Z"),
    ] {
        let (id, _) = news::store(&pool, &item(title, at, &at[..10]), "2026-11-29T09:00:00Z")
            .await
            .expect("store");
        news::link(&pool, id, nokia).await.expect("link");
    }

    let listed = news::for_instruments(&pool, &[nokia], 2)
        .await
        .expect("read");

    assert_eq!(
        listed
            .iter()
            .map(|(stored, _)| stored.title.as_str())
            .collect::<Vec<_>>(),
        ["Newest", "Middle"]
    );
}

#[tokio::test]
async fn pruning_takes_the_old_stories_and_their_links() {
    let pool = db().await;
    let nokia = instrument(&pool, "Nokia", "NOKIA.HE").await;
    let (old, _) = news::store(
        &pool,
        &item("Old", "2026-06-01T08:00:00Z", "2026-06-01"),
        "2026-06-01T09:00:00Z",
    )
    .await
    .expect("store");
    news::link(&pool, old, nokia).await.expect("link");
    let (fresh, _) = news::store(
        &pool,
        &item("Fresh", "2026-11-28T08:00:00Z", "2026-11-28"),
        "2026-11-28T09:00:00Z",
    )
    .await
    .expect("store");
    news::link(&pool, fresh, nokia).await.expect("link");

    let gone = news::prune(&pool, "2026-09-01T00:00:00Z")
        .await
        .expect("prune");

    assert_eq!(gone, 1);
    let listed = news::for_instruments(&pool, &[nokia], 10)
        .await
        .expect("read");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].0.title, "Fresh");
}
