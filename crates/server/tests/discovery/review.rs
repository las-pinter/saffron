//! The AI review: one note per top candidate, stored for the day, and skipped
//! once written.

use saffron_server::discovery;
use serde_json::Value;

use crate::support::{
    ALPHA, BETA, Fixture, discover, enable_review, fixture, instrument, script, seen_bodies,
    universe,
};

/// Enables the review and runs the daily pass.
async fn daily(f: &Fixture) {
    enable_review(f).await;
    discovery::tick(&f.app.state).await.expect("the daily pass");
}

/// A daily review stores one note per candidate and shows them on the page.
#[tokio::test]
async fn a_review_stores_the_notes_for_the_day() {
    let f = fixture().await;
    let alpha = instrument(&f.app, "Alpha ETF", "ALPHA.DE", ALPHA).await;
    let beta = instrument(&f.app, "Beta ETF", "BETA.DE", BETA).await;
    universe(&f, alpha, Some("0")).await;
    universe(&f, beta, None).await;
    script(
        &f,
        vec![serde_json::json!({
            "content": format!(
                r#"{{"notes":[{{"instrument_id":{alpha},"note":"Cheap and broad."}},
                   {{"instrument_id":{beta},"note":"A steep fall for the gain."}}]}}"#
            )
        })],
    );

    daily(&f).await;

    let view = discover(&f, &f.cookie).await;
    assert_eq!(view["reviewed_day"], "2026-11-25");
    let candidates = view["candidates"].as_array().expect("candidates");
    assert_eq!(candidates[0]["note"], "Cheap and broad.");
    assert_eq!(candidates[1]["note"], "A steep fall for the gain.");
    let seen = seen_bodies(&f);
    assert_eq!(seen.len(), 1);
    assert!(
        seen[0].contains("Review the candidates for Home."),
        "{}",
        seen[0]
    );
    assert!(seen[0].contains("Alpha ETF"), "{}", seen[0]);
}

/// Only the ten best-fitting candidates are sent to the model and stored.
#[tokio::test]
async fn a_review_reads_only_the_top_ten() {
    let f = fixture().await;
    let mut ids = Vec::new();
    for index in 1..=11 {
        let id = instrument(
            &f.app,
            &format!("Fund {index}"),
            &format!("FUND{index}.DE"),
            ALPHA,
        )
        .await;
        universe(&f, id, Some("0")).await;
        ids.push(id);
    }
    let notes: Vec<String> = ids
        .iter()
        .map(|id| format!(r#"{{"instrument_id":{id},"note":"Note {id}."}}"#))
        .collect();
    script(
        &f,
        vec![serde_json::json!({
            "content": format!(r#"{{"notes":[{}]}}"#, notes.join(","))
        })],
    );

    daily(&f).await;

    let seen = seen_bodies(&f);
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].matches("- id ").count(), 10, "{}", seen[0]);
    let view = discover(&f, &f.cookie).await;
    let written = view["candidates"]
        .as_array()
        .expect("candidates")
        .iter()
        .filter(|candidate| candidate["note"] != Value::Null)
        .count();
    assert_eq!(written, 10);
}

/// The daily job spends nothing while the switch is off, and once when it is on.
#[tokio::test]
async fn the_daily_review_waits_for_the_switch() {
    let f = fixture().await;
    let alpha = instrument(&f.app, "Alpha ETF", "ALPHA.DE", ALPHA).await;
    universe(&f, alpha, Some("0")).await;
    script(
        &f,
        vec![serde_json::json!({
            "content": format!(r#"{{"notes":[{{"instrument_id":{alpha},"note":"Fits."}}]}}"#)
        })],
    );

    discovery::tick(&f.app.state).await.expect("the scan");
    assert_eq!(seen_bodies(&f), Vec::<String>::new());

    // A new day for the scan mark, with the switch on.
    saffron_db::settings::remove(&f.app.state.pool, discovery::SCANNED_ON)
        .await
        .expect("clear the mark");
    enable_review(&f).await;
    discovery::tick(&f.app.state)
        .await
        .expect("the scan and review");

    assert_eq!(seen_bodies(&f).len(), 1);
    assert_eq!(discover(&f, &f.cookie).await["reviewed_day"], "2026-11-25");
}

/// A review already written today is not sent to the model again.
#[tokio::test]
async fn a_review_written_today_is_not_paid_for_again() {
    let f = fixture().await;
    let alpha = instrument(&f.app, "Alpha ETF", "ALPHA.DE", ALPHA).await;
    universe(&f, alpha, Some("0")).await;
    script(
        &f,
        vec![serde_json::json!({
            "content": format!(r#"{{"notes":[{{"instrument_id":{alpha},"note":"Fits."}}]}}"#)
        })],
    );
    daily(&f).await;
    assert_eq!(seen_bodies(&f).len(), 1);

    saffron_db::settings::remove(&f.app.state.pool, discovery::SCANNED_ON)
        .await
        .expect("clear the mark");
    discovery::tick(&f.app.state).await.expect("the daily pass");

    assert_eq!(seen_bodies(&f).len(), 1);
    let view = discover(&f, &f.cookie).await;
    assert_eq!(view["candidates"][0]["note"], "Fits.");
}

/// A review without any scanned candidate spends nothing and writes nothing.
#[tokio::test]
async fn a_review_without_candidates_does_not_call_the_model() {
    let f = fixture().await;

    daily(&f).await;

    assert_eq!(seen_bodies(&f), Vec::<String>::new());
    assert_eq!(discover(&f, &f.cookie).await["reviewed_day"], Value::Null);
}

/// An unreadable review is refused rather than stored.
#[tokio::test]
async fn an_unreadable_review_is_refused() {
    let f = fixture().await;
    let alpha = instrument(&f.app, "Alpha ETF", "ALPHA.DE", ALPHA).await;
    universe(&f, alpha, Some("0")).await;
    script(
        &f,
        vec![serde_json::json!({ "content": "I cannot help with that." })],
    );

    daily(&f).await;

    assert_eq!(seen_bodies(&f).len(), 1);
    assert_eq!(discover(&f, &f.cookie).await["reviewed_day"], Value::Null);
    let recorded: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'discovery.review'")
            .fetch_one(&f.app.state.pool)
            .await
            .expect("the audit log");
    assert_eq!(recorded, 0);
}

#[tokio::test]
async fn a_review_sends_its_stored_reply_budget() {
    use axum::http::StatusCode;
    use serde_json::json;

    let f = fixture().await;
    let saved = f
        .app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "ai_reply_budget_discovery": "1800" }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    let alpha = instrument(&f.app, "Alpha ETF", "ALPHA.DE", ALPHA).await;
    universe(&f, alpha, Some("0")).await;
    script(&f, vec![json!({ "content": r#"{"notes":[]}"# })]);

    daily(&f).await;

    let body: Value = serde_json::from_str(&seen_bodies(&f)[0]).expect("the request body");
    assert_eq!(body["max_tokens"], json!(1800));
}
