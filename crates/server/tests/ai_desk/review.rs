//! The weekly risk review: the Sunday 22:30 run, its figures and note, the
//! comparison with last week, and its one push.

use std::sync::{Arc, Mutex, PoisonError};

use axum::{Router, extract::State, http::HeaderMap, http::StatusCode, routing::post};
use jiff::SignedDuration;
use saffron_server::review;
use serde_json::{Value, json};

use crate::support::{Fixture, answer, fixture, script, seen_bodies, serve};

/// From the fixture's Wednesday noon (UTC) to Sunday 22:30 in Helsinki.
const TO_SUNDAY_EVENING_MINUTES: i64 = (4 * 24 + 8) * 60 + 30;

/// A session signed in at the clock's current time: the fixture's own one
/// lapses over the days these tests move through.
async fn session(f: &Fixture) -> String {
    f.app
        .login("admin", crate::common::ADMIN_PASSWORD)
        .await
        .session_cookie()
        .expect("a session")
}

async fn patch(f: &Fixture, body: Value) {
    let reply = f
        .app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&session(f).await)
        .json(body)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
}

async fn reviews(f: &Fixture) -> Vec<Value> {
    let reply = f
        .app
        .get(&format!("/api/portfolios/{}/reviews", f.portfolio))
        .cookie(&session(f).await)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json().as_array().expect("a list").clone()
}

/// Turns the review on and moves the clock to Sunday 22:30 plus `minutes`.
async fn sunday_evening(f: &Fixture, minutes: i64) {
    patch(f, json!({ "review_on": true })).await;
    f.app.advance(SignedDuration::from_mins(
        TO_SUNDAY_EVENING_MINUTES + minutes,
    ));
}

async fn tick(f: &Fixture) {
    review::tick(&f.app.state).await.expect("the review tick");
}

#[tokio::test]
async fn a_sunday_tick_writes_one_review_with_its_note() {
    let f = fixture().await;
    sunday_evening(&f, 0).await;
    script(&f, vec![answer("A steady first week.")]);

    tick(&f).await;

    let stored = reviews(&f).await;
    assert_eq!(stored.len(), 1, "{stored:?}");
    let review = &stored[0];
    assert_eq!(review["week"], "2026-11-29");
    assert_eq!(review["note"], "A steady first week.");
    assert_eq!(review["model"], "gpt-4.1");
    assert_eq!(review["facts"]["since"], Value::Null);
    assert_eq!(review["facts"]["figures"].as_array().map(Vec::len), Some(7));
    let body = &seen_bodies(&f)[0];
    assert!(
        body.contains("Write the weekly risk note for Home, week ending 2026-11-29."),
        "{body}"
    );
    assert!(body.contains("largest holding: 54.5455% (red)"), "{body}");
    // Figures only: neither the total value nor a holding's amount.
    assert!(!body.contains("1100"), "{body}");
    assert!(!body.contains("600"), "{body}");
}

#[tokio::test]
async fn the_note_is_asked_within_its_own_reply_budget() {
    let f = fixture().await;
    patch(&f, json!({ "ai_reply_budget_review": "650" })).await;
    sunday_evening(&f, 0).await;
    script(&f, vec![answer("A note.")]);

    tick(&f).await;

    let body = &seen_bodies(&f)[0];
    assert!(body.contains("\"max_tokens\":650"), "{body}");
}

#[tokio::test]
async fn a_repeat_tick_writes_nothing() {
    let f = fixture().await;
    sunday_evening(&f, 0).await;
    script(&f, vec![answer("A note."), answer("A second note.")]);
    tick(&f).await;
    // A pass whose week mark was never written runs again.
    sqlx::query("DELETE FROM settings WHERE key = 'review.ran_on'")
        .execute(&f.app.state.pool)
        .await
        .expect("clear the mark");

    tick(&f).await;

    assert_eq!(reviews(&f).await.len(), 1);
    assert_eq!(
        seen_bodies(&f).len(),
        1,
        "the stored week is not paid again"
    );
}

#[tokio::test]
async fn without_a_provider_the_review_carries_the_figures_only() {
    let f = fixture().await;
    saffron_db::settings::remove(&f.app.state.pool, saffron_server::ai::PROVIDER)
        .await
        .expect("no provider");
    sunday_evening(&f, 0).await;

    tick(&f).await;

    let stored = reviews(&f).await;
    assert_eq!(stored.len(), 1, "{stored:?}");
    assert_eq!(stored[0]["note"], Value::Null);
    assert_eq!(stored[0]["model"], Value::Null);
    assert_eq!(
        stored[0]["facts"]["figures"].as_array().map(Vec::len),
        Some(7)
    );
    assert_eq!(seen_bodies(&f).len(), 0);
}

#[tokio::test]
async fn the_review_waits_for_sunday_half_past_ten_and_its_switch() {
    let f = fixture().await;
    sunday_evening(&f, -1).await;

    tick(&f).await;
    assert_eq!(reviews(&f).await.len(), 0, "22:29 is too early");

    patch(&f, json!({ "review_on": false })).await;
    f.app.advance(SignedDuration::from_mins(1));
    tick(&f).await;
    assert_eq!(reviews(&f).await.len(), 0, "the switch is off");

    // Monday is too late: the week was not reviewed and stays so.
    patch(&f, json!({ "review_on": true })).await;
    f.app.advance(SignedDuration::from_hours(2));
    tick(&f).await;
    assert_eq!(reviews(&f).await.len(), 0, "Monday is not Sunday");
}

#[tokio::test]
async fn the_next_week_compares_with_the_last_and_counts_its_alerts() {
    let f = fixture().await;
    sunday_evening(&f, 0).await;
    script(&f, vec![answer("First."), answer("Second.")]);
    tick(&f).await;
    // The largest holding's lines move above it, so it turns green; one alert
    // fires during the week.
    saffron_db::risk::store(
        &f.app.state.pool,
        f.portfolio,
        &[(
            saffron_core::risk::Figure::LargestHolding,
            saffron_core::risk::Thresholds {
                amber: "60".parse().expect("decimal"),
                red: "70".parse().expect("decimal"),
            },
        )],
    )
    .await
    .expect("the lines");
    f.app.advance(SignedDuration::from_hours(3 * 24));
    sqlx::query(
        "INSERT INTO alerts (rule_id, portfolio_id, value, threshold, fired_at, grade)
         SELECT id, portfolio_id, '8', '7', '2026-12-02T20:00:00Z', 'act'
         FROM alert_rules WHERE portfolio_id = ? AND kind = 'market_fall'",
    )
    .bind(f.portfolio)
    .execute(&f.app.state.pool)
    .await
    .expect("an alert");
    f.app.advance(SignedDuration::from_hours(4 * 24));

    tick(&f).await;

    let stored = reviews(&f).await;
    assert_eq!(stored.len(), 2, "{stored:?}");
    let newest = &stored[0];
    assert_eq!(newest["week"], "2026-12-06");
    assert_eq!(newest["facts"]["since"], "2026-11-29");
    // Each exposure share sits beside the earlier review's.
    let shares = newest["facts"]["exposure"].as_array().expect("shares");
    assert_ne!(shares.as_slice(), &[] as &[Value]);
    for share in shares {
        assert_eq!(share["before_percent"], share["percent"], "{share}");
    }
    let holding = newest["facts"]["figures"]
        .as_array()
        .expect("figures")
        .iter()
        .find(|figure| figure["key"] == "largest_holding")
        .expect("the largest holding")
        .clone();
    assert_eq!(holding["level"], "green");
    assert_eq!(holding["before_level"], "red");
    assert_eq!(
        newest["facts"]["alerts"],
        json!([{ "kind": "market_fall", "grade": "act", "count": 1 }])
    );
    let body = &seen_bodies(&f)[1];
    assert!(
        body.contains("largest holding: 54.5455% (green); last week 54.5455% (red)"),
        "{body}"
    );
    assert!(body.contains("- market fall, act: 1"), "{body}");
}

/// What the mock ntfy server received: each push's title and body.
type Pushes = Arc<Mutex<Vec<(String, String)>>>;

async fn record(State(log): State<Pushes>, headers: HeaderMap, body: String) -> StatusCode {
    let title = headers
        .get("Title")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    log.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((title, body));
    StatusCode::OK
}

#[tokio::test]
async fn a_review_is_pushed_once_even_when_the_days_act_pushes_are_spent() {
    let f = fixture().await;
    // Three act alerts were pushed earlier this Sunday: the day's cap is spent.
    sqlx::query(
        "INSERT INTO alerts (rule_id, portfolio_id, value, threshold, fired_at, grade, pushed_at)
         SELECT id, portfolio_id, '8', '7', '2026-11-29T12:00:00Z', 'act', '2026-11-29T12:00:00Z'
         FROM alert_rules, (SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3)
         WHERE portfolio_id = ? AND kind = 'market_fall'",
    )
    .bind(f.portfolio)
    .execute(&f.app.state.pool)
    .await
    .expect("three pushed alerts");
    let log: Pushes = Arc::new(Mutex::new(Vec::new()));
    let url = serve(
        Router::new()
            .route("/{*topic}", post(record))
            .with_state(Arc::clone(&log)),
    )
    .await;
    patch(&f, json!({ "ntfy_url": url, "ntfy_topic": "saffron" })).await;
    sunday_evening(&f, 0).await;
    script(&f, vec![answer("A calm week.")]);
    tick(&f).await;
    sqlx::query("DELETE FROM settings WHERE key = 'review.ran_on'")
        .execute(&f.app.state.pool)
        .await
        .expect("clear the mark");

    tick(&f).await;

    let pushes = log.lock().unwrap_or_else(PoisonError::into_inner).clone();
    assert_eq!(pushes.len(), 1, "{pushes:?}");
    let (title, body) = &pushes[0];
    assert_eq!(title, "Saffron: Home weekly review");
    let stored = reviews(&f).await;
    let count = |level: &str| {
        stored[0]["facts"]["figures"]
            .as_array()
            .expect("figures")
            .iter()
            .filter(|figure| figure["level"] == level)
            .count()
    };
    assert!(count("red") > 0, "the fixture has a red figure");
    assert!(
        body.starts_with(&format!(
            "Risk figures: {} red, {} amber. Alerts this week: 3.",
            count("red"),
            count("amber")
        )),
        "{body}"
    );
    assert!(body.ends_with("\n\nA calm week."), "{body}");
}
