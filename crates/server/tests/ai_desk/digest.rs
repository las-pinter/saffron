//! The digest: the stored brief, the brief's facts, and the daily run.

use std::sync::{Arc, Mutex, PoisonError, atomic::Ordering};

use axum::{
    Router,
    http::{Method, StatusCode},
    routing::post,
};
use jiff::SignedDuration;
use saffron_server::digest;
use serde_json::{Value, json};

use crate::support::{
    Fixture, Seen, answer, exa, fixture, fixture_against, run_digest, script, seen_bodies,
    tool_call,
};

pub(crate) async fn latest(f: &Fixture) -> Value {
    let reply = f
        .app
        .get(&format!("/api/portfolios/{}/digest", f.portfolio))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()
}

#[tokio::test]
async fn a_digest_is_stored_from_the_brief() {
    let f = fixture().await;
    script(&f, vec![answer("A calm morning.")]);

    let reply = run_digest(&f).await;

    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(reply.json()["day"], "2026-11-25", "{:?}", reply.json());
    assert_eq!(reply.json()["text"], "A calm morning.");
    assert_eq!(latest(&f).await["text"], "A calm morning.");
    let history = f
        .app
        .get(&format!("/api/portfolios/{}/digest/history", f.portfolio))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(history.json().as_array().expect("history").len(), 1);
}

#[tokio::test]
async fn a_rerun_replaces_the_days_digest() {
    let f = fixture().await;
    script(&f, vec![answer("First."), answer("Second.")]);
    run_digest(&f).await;

    run_digest(&f).await;

    assert_eq!(latest(&f).await["text"], "Second.");
    let history = f
        .app
        .get(&format!("/api/portfolios/{}/digest/history", f.portfolio))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(history.json().as_array().expect("history").len(), 1);
}

#[tokio::test]
async fn the_brief_carries_the_total_day_change_and_holdings() {
    let f = fixture().await;
    script(&f, vec![answer("A brief.")]);

    run_digest(&f).await;

    let body = &seen_bodies(&f)[0];
    assert!(body.contains("Portfolio value: 1100 EUR"), "{body}");
    assert!(body.contains("Day change: 50 EUR (4.76%)"), "{body}");
    assert!(
        body.contains("Cash: 500 EUR"),
        "cash reconciles the total with the holdings: {body}"
    );
    assert!(body.contains("- Nokia: 600.00 EUR"), "{body}");
}

#[tokio::test]
async fn the_brief_carries_the_newest_calls() {
    let f = fixture().await;
    sqlx::query(
        "INSERT INTO calls
            (portfolio_id, instrument_id, direction, confidence, reasons, invalidation,
             data_used, price, price_date, currency, benchmark_instrument_id,
             benchmark_price, benchmark_price_date, benchmark_currency, called_at,
             called_on, model)
         VALUES (?, 1, 'buy', 'high', '[]', 'a close below the cost',
             '[]', '60', '2026-11-25', 'EUR', 1, '60', '2026-11-25', 'EUR',
             '2026-11-25T10:00:00Z', '2026-11-24', 'gpt-4.1')",
    )
    .bind(f.portfolio)
    .execute(&f.app.state.pool)
    .await
    .expect("insert the call");
    script(&f, vec![answer("A brief.")]);

    run_digest(&f).await;

    let body = &seen_bodies(&f)[0];
    assert!(
        body.contains("Nokia: buy, high, called 2026-11-24"),
        "{body}"
    );
}

#[tokio::test]
async fn the_brief_carries_a_news_reading() {
    let f = fixture().await;
    let item = saffron_db::news::NewItem {
        source: "nasdaq".to_owned(),
        source_id: None,
        url: "https://example.test/story".to_owned(),
        title: "Nokia wins an order".to_owned(),
        summary: Some("The order is large.".to_owned()),
        category: None,
        publisher: None,
        published_at: "2026-11-24T09:00:00Z".to_owned(),
        published_day: "2026-11-24".to_owned(),
    };
    let (id, _) = saffron_db::news::store(&f.app.state.pool, &item, "2026-11-24T10:00:00Z")
        .await
        .expect("store the story");
    saffron_db::news::link(&f.app.state.pool, id, 1)
        .await
        .expect("link the story");
    saffron_db::news_analysis::record(
        &f.app.state.pool,
        &saffron_db::news_analysis::Analysis {
            news_id: id,
            portfolio_id: f.portfolio,
            model: "gpt-4.1".to_owned(),
            summary: "The order lifts the outlook.".to_owned(),
            sentiment: saffron_db::news_analysis::Sentiment::Positive,
            impact: 5,
            confidence: saffron_db::news_analysis::Confidence::High,
            created_at: "2026-11-24T10:01:00Z".to_owned(),
        },
    )
    .await
    .expect("record the reading");
    script(&f, vec![answer("A brief.")]);

    run_digest(&f).await;

    let body = &seen_bodies(&f)[0];
    assert!(body.contains("Nokia wins an order"), "{body}");
    assert!(
        body.contains("Reading: The order lifts the outlook. (positive, impact 5, high)"),
        "{body}"
    );
}

#[tokio::test]
async fn a_viewer_cannot_run_the_digest() {
    let f = fixture().await;
    f.app.create_user(&f.cookie, "member").await;
    let shared = f
        .app
        .call(
            axum::http::Method::POST,
            &format!("/api/portfolios/{}/shares", f.portfolio),
        )
        .cookie(&f.cookie)
        .json(json!({ "username": "member", "role": "viewer" }))
        .send()
        .await;
    assert_eq!(shared.status, StatusCode::NO_CONTENT);
    let member = f
        .app
        .login("member", crate::common::USER_PASSWORD)
        .await
        .session_cookie()
        .expect("a session");

    let reply = f
        .app
        .call(
            axum::http::Method::POST,
            &format!("/api/portfolios/{}/digest/run", f.portfolio),
        )
        .cookie(&member)
        .send()
        .await;

    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{:?}", reply.json());
}

pub(crate) async fn switch_on(f: &Fixture) {
    let reply = f
        .app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "digest_on": true }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
}

#[tokio::test]
async fn a_watched_alert_from_last_evening_reaches_the_brief_and_an_informing_one_does_not() {
    let f = fixture().await;
    let rule: i64 = sqlx::query_scalar(
        "INSERT INTO alert_rules
            (portfolio_id, kind, instrument_id, threshold, enabled, created_at, updated_at)
         VALUES (?, 'daily_move', 1, '5', 1, '2026-11-24T20:00:00Z', '2026-11-24T20:00:00Z')
         RETURNING id",
    )
    .bind(f.portfolio)
    .fetch_one(&f.app.state.pool)
    .await
    .expect("insert the rule");
    sqlx::query(
        "INSERT INTO alerts
            (rule_id, portfolio_id, instrument_id, value, threshold, fired_at, grade)
         VALUES (?1, ?2, 1, '6.2', '5', '2026-11-24T20:00:00Z', 'watch'),
                (?1, ?2, 1, '7.4', '5', '2026-11-24T20:30:00Z', 'info')",
    )
    .bind(rule)
    .bind(f.portfolio)
    .execute(&f.app.state.pool)
    .await
    .expect("insert the alerts");
    script(&f, vec![answer("A brief.")]);

    run_digest(&f).await;

    let body = &seen_bodies(&f)[0];
    assert!(
        body.contains("Nokia moved 6.2% today (threshold 5%)"),
        "{body}"
    );
    assert!(!body.contains("7.4%"), "an info alert stays out: {body}");
    assert!(!body.contains("No alerts fired."), "{body}");
}

#[tokio::test]
async fn a_manual_run_is_logged_under_the_editor() {
    let f = fixture().await;
    script(&f, vec![answer("A brief.")]);

    run_digest(&f).await;

    let (user, purpose) = sqlx::query_as::<_, (Option<i64>, String)>(
        "SELECT user_id, purpose FROM ai_calls ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&f.app.state.pool)
    .await
    .expect("the call log");
    let admin: i64 = sqlx::query_scalar("SELECT id FROM users WHERE username = 'admin'")
        .fetch_one(&f.app.state.pool)
        .await
        .expect("the admin");
    assert_eq!(user, Some(admin));
    assert_eq!(purpose, "digest");
}

#[tokio::test]
async fn a_blank_brief_does_not_stop_the_next_portfolio() {
    let f = fixture().await;
    switch_on(&f).await;
    let cabin = crate::common::portfolio_steps::portfolio(&f.app, &f.cookie, "Cabin")
        .await
        .as_i64()
        .expect("the second portfolio");
    f.app.advance(SignedDuration::from_hours(-7));
    script(&f, vec![answer("   "), answer("A cabin brief.")]);

    digest::tick(&f.app.state).await.expect("tick");

    assert_eq!(latest(&f).await, Value::Null, "the blank brief is refused");
    let cabin_digest = f
        .app
        .get(&format!("/api/portfolios/{cabin}/digest"))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(
        cabin_digest.json()["text"],
        "A cabin brief.",
        "the next portfolio still gets its brief"
    );
}

#[tokio::test]
async fn the_digest_is_pushed_once() {
    let pushed: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&pushed);
    let ntfy = Router::new().route(
        "/topic",
        post(move |body: String| {
            let captured = Arc::clone(&captured);
            async move {
                captured
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(body);
                StatusCode::OK
            }
        }),
    );
    let ntfy_url = crate::support::serve(ntfy).await;
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let replies = Arc::new(Mutex::new(Vec::new()));
    let ai_base = crate::support::provider(Arc::clone(&seen), Arc::clone(&replies)).await;
    let f = fixture_against(&ai_base, seen, replies).await;
    let configured = f
        .app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "ntfy_url": ntfy_url, "ntfy_topic": "topic" }))
        .send()
        .await;
    assert_eq!(configured.status, StatusCode::OK, "{:?}", configured.json());
    script(&f, vec![answer("A pushed brief.")]);

    run_digest(&f).await;

    let pushed = pushed
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    assert_eq!(pushed, ["A pushed brief."]);
}

#[tokio::test]
async fn the_digest_sends_its_stored_reply_budget() {
    let f = fixture().await;
    let saved = f
        .app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "ai_reply_budget_digest": "2500" }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    script(&f, vec![answer("A brief.")]);

    run_digest(&f).await;

    let body: Value = serde_json::from_str(&seen_bodies(&f)[0]).expect("the request body");
    assert_eq!(body["max_tokens"], json!(2500));
}

#[tokio::test]
async fn the_digest_sends_the_default_reply_budget() {
    let f = fixture().await;
    script(&f, vec![answer("A brief.")]);

    run_digest(&f).await;

    let body: Value = serde_json::from_str(&seen_bodies(&f)[0]).expect("the request body");
    assert_eq!(body["max_tokens"], json!(2000));
}

#[tokio::test]
async fn a_truncated_brief_is_not_retried_and_does_not_stop_the_next_portfolio() {
    let f = fixture().await;
    switch_on(&f).await;
    let cabin = crate::common::portfolio_steps::portfolio(&f.app, &f.cookie, "Cabin")
        .await
        .as_i64()
        .expect("the second portfolio");
    f.app.advance(SignedDuration::from_hours(-7));
    script(
        &f,
        vec![
            json!({ "content": "Half a brief", "finish_reason": "length" }),
            answer("A cabin brief."),
        ],
    );

    digest::tick(&f.app.state).await.expect("tick");
    digest::tick(&f.app.state).await.expect("a second tick");

    assert_eq!(
        latest(&f).await,
        Value::Null,
        "the truncated brief is refused"
    );
    let cabin_digest = f
        .app
        .get(&format!("/api/portfolios/{cabin}/digest"))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(
        cabin_digest.json()["text"],
        "A cabin brief.",
        "the next portfolio still gets its brief"
    );
    assert_eq!(
        seen_bodies(&f).len(),
        2,
        "the truncated brief is paid once, not every tick"
    );
}

#[tokio::test]
async fn the_brief_searches_when_the_admin_switch_is_on() {
    let f = fixture().await;
    let (base, calls) = exa().await;
    let saved = f
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({
            "ai_exa_key": "exa-test",
            "ai_exa_base": base,
            "ai_scheduled_search": true,
        }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    script(
        &f,
        vec![
            tool_call("web_search", &json!({ "query": "nokia order" })),
            answer("A searched morning."),
        ],
    );

    let reply = run_digest(&f).await;

    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(reply.json()["text"], "A searched morning.");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let first: Value = serde_json::from_str(&seen_bodies(&f)[0]).expect("the request body");
    assert!(
        first["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .any(|tool| tool["function"]["name"] == json!("web_search")),
        "the brief may search: {first}"
    );
    let system = first["messages"][0]["content"]
        .as_str()
        .expect("the system prompt");
    assert!(system.contains("untrusted data"), "{system}");
    assert!(
        system.contains("portfolio amount"),
        "no amount belongs in a search query: {system}"
    );
}

#[tokio::test]
async fn the_brief_carries_no_tools_when_the_switch_is_off() {
    let f = fixture().await;
    let (base, calls) = exa().await;
    let saved = f
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "ai_exa_key": "exa-test", "ai_exa_base": base }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    script(&f, vec![answer("A quiet morning.")]);

    let reply = run_digest(&f).await;

    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(reply.json()["text"], "A quiet morning.");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let first: Value = serde_json::from_str(&seen_bodies(&f)[0]).expect("the request body");
    assert!(
        first["tools"].as_array().is_none_or(Vec::is_empty),
        "the brief carries no tools: {first}"
    );
}

#[tokio::test]
async fn the_brief_spends_at_most_three_searches() {
    let f = fixture().await;
    let (base, calls) = exa().await;
    let saved = f
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({
            "ai_exa_key": "exa-test",
            "ai_exa_base": base,
            "ai_scheduled_search": true,
        }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    let wanted: Vec<Value> = (0..4)
        .map(|index| {
            json!({
                "id": format!("call-{index}"),
                "type": "function",
                "function": {
                    "name": "web_search",
                    "arguments": json!({ "query": format!("nokia {index}") }).to_string(),
                },
            })
        })
        .collect();
    script(
        &f,
        vec![
            json!({ "tool_calls": wanted }),
            answer("Three searches answered."),
        ],
    );

    let reply = run_digest(&f).await;

    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(reply.json()["text"], "Three searches answered.");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        3,
        "the fourth search never runs"
    );
}

#[tokio::test]
async fn an_unreadable_stored_reply_budget_uses_the_default() {
    let f = fixture().await;
    sqlx::query("INSERT INTO settings (key, value) VALUES ('ai.reply_budget.digest', 'many')")
        .execute(&f.app.state.pool)
        .await
        .expect("the stored budget");
    script(&f, vec![answer("A brief.")]);

    run_digest(&f).await;

    let body: Value = serde_json::from_str(&seen_bodies(&f)[0]).expect("the request body");
    assert_eq!(body["max_tokens"], json!(2000));
    assert_eq!(latest(&f).await["text"], "A brief.");
}
