//! The daily digest job: the 07:00 clock, the day marks, and the retries.

use std::sync::{Arc, Mutex, PoisonError};

use axum::{Router, http::StatusCode, routing::post};
use jiff::SignedDuration;
use saffron_server::digest;
use serde_json::{Value, json};

use crate::support::{Seen, answer, fixture, fixture_against, script, seen_bodies};

use super::digest::{latest, switch_on};

#[tokio::test]
async fn the_daily_job_waits_until_seven() {
    let f = fixture().await;
    switch_on(&f).await;
    f.app.advance(SignedDuration::from_hours(-8));

    digest::tick(&f.app.state).await.expect("tick");

    assert_eq!(seen_bodies(&f).len(), 0);
    assert_eq!(latest(&f).await, Value::Null);
}

#[tokio::test]
async fn a_stored_portfolio_is_not_rewritten_on_a_retry() {
    let f = fixture().await;
    switch_on(&f).await;
    f.app.advance(SignedDuration::from_hours(-7));
    script(&f, vec![answer("A brief.")]);
    digest::tick(&f.app.state).await.expect("first tick");
    // Simulate a failed pass whose day mark was never written.
    sqlx::query("DELETE FROM settings WHERE key = 'digest.ran_on'")
        .execute(&f.app.state.pool)
        .await
        .expect("clear the mark");

    digest::tick(&f.app.state).await.expect("retry tick");

    assert_eq!(
        seen_bodies(&f).len(),
        1,
        "the stored brief is not rewritten"
    );
}

#[tokio::test]
async fn a_failed_pass_is_retried() {
    let failing = Arc::new(Mutex::new(true));
    let state = Arc::clone(&failing);
    let mock = Router::new().route(
        "/chat/completions",
        post(move || {
            let state = Arc::clone(&state);
            async move {
                if std::mem::replace(
                    &mut *state.lock().unwrap_or_else(PoisonError::into_inner),
                    false,
                ) {
                    return (
                        StatusCode::SERVICE_UNAVAILABLE,
                        serde_json::json!({}).to_string(),
                    );
                }
                (
                    StatusCode::OK,
                    serde_json::json!({
                        "model": "gpt-4.1",
                        "choices": [{ "message": { "content": "A late brief." } }],
                        "usage": { "prompt_tokens": 1, "completion_tokens": 1 },
                    })
                    .to_string(),
                )
            }
        }),
    );
    let base = crate::support::serve(mock).await;
    let f = crate::support::fixture_against(
        &base,
        Arc::new(Mutex::new(Vec::new())),
        Arc::new(Mutex::new(Vec::new())),
    )
    .await;
    switch_on(&f).await;
    f.app.advance(SignedDuration::from_hours(-7));

    digest::tick(&f.app.state).await.expect("a failed tick");
    assert_eq!(latest(&f).await, Value::Null);
    digest::tick(&f.app.state).await.expect("a retried tick");

    assert_eq!(latest(&f).await["text"], "A late brief.");
}

#[tokio::test]
async fn a_permanent_failure_marks_the_day() {
    let f = fixture().await;
    switch_on(&f).await;
    let capped = f
        .app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "ai_cap_eur": "0" }))
        .send()
        .await;
    assert_eq!(capped.status, StatusCode::OK, "{:?}", capped.json());
    f.app.advance(SignedDuration::from_hours(-7));

    digest::tick(&f.app.state).await.expect("a refused tick");

    assert_eq!(seen_bodies(&f).len(), 0, "the cap stops the request");
    let mark = saffron_db::settings::get(&f.app.state.pool, "digest.ran_on")
        .await
        .expect("read the mark");
    assert_eq!(mark.as_deref(), Some("2026-11-25"));
    digest::tick(&f.app.state).await.expect("a settled tick");
    assert_eq!(
        seen_bodies(&f).len(),
        0,
        "a permanent failure is not retried"
    );
    assert_eq!(latest(&f).await, Value::Null);
}

#[tokio::test]
async fn a_marked_day_is_not_rebuilt() {
    let f = fixture().await;
    switch_on(&f).await;
    f.app.advance(SignedDuration::from_hours(-7));
    script(&f, vec![answer("A brief.")]);
    digest::tick(&f.app.state).await.expect("first tick");
    sqlx::query("DELETE FROM digests")
        .execute(&f.app.state.pool)
        .await
        .expect("forget the digest");

    digest::tick(&f.app.state).await.expect("same-day tick");

    assert_eq!(
        seen_bodies(&f).len(),
        1,
        "the day's mark alone stops the pass"
    );
    assert_eq!(latest(&f).await, Value::Null);
}

#[tokio::test]
async fn a_blank_brief_is_not_retried() {
    let f = fixture().await;
    switch_on(&f).await;
    f.app.advance(SignedDuration::from_hours(-7));
    script(&f, vec![answer("   "), answer("A second try.")]);

    digest::tick(&f.app.state).await.expect("a blank tick");

    assert_eq!(latest(&f).await, Value::Null);
    let mark = saffron_db::settings::get(&f.app.state.pool, "digest.ran_on")
        .await
        .expect("read the mark");
    assert_eq!(mark.as_deref(), Some("2026-11-25"));
    digest::tick(&f.app.state).await.expect("a settled tick");
    assert_eq!(
        seen_bodies(&f).len(),
        1,
        "a blank brief is not paid for again every minute"
    );
}

#[tokio::test]
async fn a_blank_portfolio_is_skipped_while_another_retries() {
    let hits = Arc::new(Mutex::new(0_u32));
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&seen);
    let counted = Arc::clone(&hits);
    let mock = Router::new().route(
        "/chat/completions",
        post(move |body: String| {
            let counted = Arc::clone(&counted);
            let recorded = Arc::clone(&recorded);
            async move {
                recorded
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(body);
                let mut hits = counted.lock().unwrap_or_else(PoisonError::into_inner);
                *hits += 1;
                match *hits {
                    1 => (
                        StatusCode::OK,
                        json!({
                            "model": "gpt-4.1",
                            "choices": [{ "message": { "content": "   " } }],
                            "usage": { "prompt_tokens": 1, "completion_tokens": 1 },
                        })
                        .to_string(),
                    ),
                    2 => (StatusCode::SERVICE_UNAVAILABLE, "{}".to_owned()),
                    _ => (
                        StatusCode::OK,
                        json!({
                            "model": "gpt-4.1",
                            "choices": [{ "message": { "content": "A cabin brief." } }],
                            "usage": { "prompt_tokens": 1, "completion_tokens": 1 },
                        })
                        .to_string(),
                    ),
                }
            }
        }),
    );
    let base = crate::support::serve(mock).await;
    let f =
        crate::support::fixture_against(&base, Arc::clone(&seen), Arc::new(Mutex::new(Vec::new())))
            .await;
    switch_on(&f).await;
    let cabin = crate::common::portfolio_steps::portfolio(&f.app, &f.cookie, "Cabin")
        .await
        .as_i64()
        .expect("the second portfolio");
    f.app.advance(SignedDuration::from_hours(-7));

    digest::tick(&f.app.state).await.expect("first tick");
    digest::tick(&f.app.state).await.expect("second tick");

    let bodies = seen_bodies(&f);
    assert_eq!(bodies.len(), 3, "the blank portfolio is not asked again");
    assert!(
        bodies[2].contains("Write today's brief for Cabin."),
        "{:?}",
        bodies[2]
    );
    assert_eq!(latest(&f).await, Value::Null);
    let cabin_digest = f
        .app
        .get(&format!("/api/portfolios/{cabin}/digest"))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(cabin_digest.json()["text"], "A cabin brief.");
}

#[tokio::test]
async fn an_unreadable_brief_is_retried() {
    let hits = Arc::new(Mutex::new(0_u32));
    let counted = Arc::clone(&hits);
    let mock = Router::new().route(
        "/chat/completions",
        post(move || {
            let counted = Arc::clone(&counted);
            async move {
                let mut hits = counted.lock().unwrap_or_else(PoisonError::into_inner);
                *hits += 1;
                if *hits == 1 {
                    return (StatusCode::OK, "{}".to_owned());
                }
                (
                    StatusCode::OK,
                    json!({
                        "model": "gpt-4.1",
                        "choices": [{ "message": { "content": "A late brief." } }],
                        "usage": { "prompt_tokens": 1, "completion_tokens": 1 },
                    })
                    .to_string(),
                )
            }
        }),
    );
    let base = crate::support::serve(mock).await;
    let f = fixture_against(
        &base,
        Arc::new(Mutex::new(Vec::new())),
        Arc::new(Mutex::new(Vec::new())),
    )
    .await;
    switch_on(&f).await;
    f.app.advance(SignedDuration::from_hours(-7));

    digest::tick(&f.app.state)
        .await
        .expect("an unreadable tick");
    assert_eq!(latest(&f).await, Value::Null);
    digest::tick(&f.app.state).await.expect("a retried tick");

    assert_eq!(latest(&f).await["text"], "A late brief.");
}

#[tokio::test]
async fn the_daily_job_is_off_by_default() {
    let f = fixture().await;
    f.app.advance(SignedDuration::from_hours(-7));
    script(&f, vec![answer("A brief.")]);

    digest::tick(&f.app.state).await.expect("tick");

    assert_eq!(seen_bodies(&f).len(), 0);
}

#[tokio::test]
async fn the_daily_job_runs_once_per_local_day() {
    let f = fixture().await;
    switch_on(&f).await;
    f.app.advance(SignedDuration::from_hours(-7));
    script(&f, vec![answer("A brief."), answer("Another brief.")]);

    digest::tick(&f.app.state).await.expect("first tick");
    digest::tick(&f.app.state).await.expect("same-day tick");
    assert_eq!(seen_bodies(&f).len(), 1);

    f.app.advance(SignedDuration::from_hours(24));
    digest::tick(&f.app.state).await.expect("next-day tick");
    assert_eq!(seen_bodies(&f).len(), 2);
}
