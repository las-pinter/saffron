//! One reading: what it takes, what it stores, and the alert it raises.

use std::sync::{Arc, Mutex, PoisonError, atomic::Ordering};

use axum::{
    Router,
    extract::State,
    http::{StatusCode, header},
    response::IntoResponse,
    routing::post,
};
use saffron_server::news::impact;
use serde_json::{Value, json};

use crate::support::{
    Reply, Seen, add_rule, fixture, fixture_against, fixture_scripted, inbox, news_list, reading,
    run, serve, story,
};

async fn unavailable() -> impl IntoResponse {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::CONTENT_TYPE, "application/json")],
        r#"{"error":{"message":"the model is busy"}}"#,
    )
}

#[tokio::test]
async fn an_item_searches_once_when_the_switch_is_on() {
    let (f, calls) = fixture_scripted(vec![
        json!({ "tool_calls": [
            {
                "id": "call-1", "type": "function",
                "function": {
                    "name": "web_search",
                    "arguments": json!({ "query": "nokia order" }).to_string(),
                },
            },
            {
                "id": "call-2", "type": "function",
                "function": {
                    "name": "web_search",
                    "arguments": json!({ "query": "nokia more" }).to_string(),
                },
            },
        ] }),
        json!({ "content": reading("positive", 5) }),
    ])
    .await;
    story(&f, "Nokia wins a network order").await;
    add_rule(&f, "4").await;

    let run = run(&f).await;

    assert_eq!(run["analyzed"], 1, "{run}");
    assert_eq!(calls.load(Ordering::SeqCst), 1, "one search per item");
    let seen = f
        .seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    assert_eq!(seen.len(), 2, "the tool round and the closing answer");
    let first: Value = serde_json::from_str(&seen[0]).expect("the first body");
    assert!(
        first["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .any(|tool| tool["function"]["name"] == json!("web_search")),
        "the item may search: {first}"
    );
    let second: Value = serde_json::from_str(&seen[1]).expect("the second body");
    assert!(
        second["tools"].as_array().is_none_or(Vec::is_empty),
        "the closing turn carries no tools: {second}"
    );
}

#[tokio::test]
async fn an_unoffered_call_spends_no_search_from_the_item() {
    let (f, calls) = fixture_scripted(vec![
        json!({ "tool_calls": [
            {
                "id": "call-1", "type": "function",
                "function": {
                    "name": "portfolio_summary",
                    "arguments": json!({ "portfolio_id": 1 }).to_string(),
                },
            },
            {
                "id": "call-2", "type": "function",
                "function": {
                    "name": "web_search",
                    "arguments": json!({ "query": "nokia order" }).to_string(),
                },
            },
        ] }),
        json!({ "content": reading("positive", 5) }),
    ])
    .await;
    story(&f, "Nokia wins a network order").await;
    add_rule(&f, "4").await;

    let run = run(&f).await;

    assert_eq!(run["analyzed"], 1, "{run}");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "the refused call leaves the item its one search"
    );
}

#[tokio::test]
async fn an_item_carries_no_tools_when_the_switch_is_off() {
    let f = fixture().await;
    story(&f, "Nokia wins a network order").await;
    add_rule(&f, "4").await;

    run(&f).await;

    let seen = f
        .seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let first: Value = serde_json::from_str(&seen[0]).expect("the request body");
    assert!(
        first["tools"].as_array().is_none_or(Vec::is_empty),
        "the item carries no tools: {first}"
    );
}

#[tokio::test]
async fn a_transient_provider_error_is_not_charged_against_the_item() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let reply = Arc::new(Mutex::new(String::new()));
    let base = serve(Router::new().route("/chat/completions", post(unavailable))).await;
    let f = fixture_against(&base, seen, reply).await;
    story(&f, "Nokia wins a network order").await;
    add_rule(&f, "4").await;

    let run = run(&f).await;

    assert_eq!(run["analyzed"], 0, "{run}");
    assert_eq!(run["stopped"], true, "{run}");
    let attempts: i64 = sqlx::query_scalar("SELECT count(*) FROM news_analysis_attempts")
        .fetch_one(&f.app.state.pool)
        .await
        .expect("the attempts");
    assert_eq!(attempts, 0, "a busy provider is not a failed try");
}

#[tokio::test]
async fn the_prompt_carries_the_position_value_and_currency() {
    let f = fixture().await;
    story(&f, "Nokia wins a network order").await;
    add_rule(&f, "4").await;

    run(&f).await;

    let seen = f
        .seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    assert_eq!(seen.len(), 1);
    assert!(seen[0].contains("600.00 EUR"), "{}", seen[0]);
    assert!(seen[0].contains("weight 100.0%"), "{}", seen[0]);
}

#[tokio::test]
async fn a_high_impact_item_is_read_once_and_alerts_once() {
    let f = fixture().await;
    story(&f, "Nokia wins a network order").await;
    add_rule(&f, "4").await;

    let first = run(&f).await;
    assert_eq!(first["analyzed"], 1, "{first}");
    assert_eq!(first["alerts"], 1, "{first}");

    let second = run(&f).await;
    assert_eq!(second["analyzed"], 0, "{second}");
    assert_eq!(second["alerts"], 0, "{second}");

    let alerts = inbox(&f).await;
    assert_eq!(alerts.len(), 1, "{alerts:?}");
    assert_eq!(alerts[0]["kind"], "news_impact");
    assert_eq!(alerts[0]["detail"], "Nokia wins a network order");
    assert_eq!(alerts[0]["value"], "5");
    assert_eq!(alerts[0]["grade"], "act", "impact 5 takes the rule's grade");
}

#[tokio::test]
async fn an_impact_below_five_takes_the_rules_lower_grade() {
    let f = fixture().await;
    *f.reply.lock().unwrap_or_else(PoisonError::into_inner) = reading("negative", 4);
    story(&f, "Nokia loses a large order").await;
    add_rule(&f, "4").await;

    run(&f).await;

    let alerts = inbox(&f).await;
    assert_eq!(alerts.len(), 1, "{alerts:?}");
    assert_eq!(alerts[0]["value"], "4");
    assert_eq!(alerts[0]["grade"], "watch");
}

#[tokio::test]
async fn a_low_impact_item_is_read_without_an_alert() {
    let f = fixture().await;
    *f.reply.lock().unwrap_or_else(PoisonError::into_inner) = reading("negative", 2);
    story(&f, "Nokia loses a small order").await;
    add_rule(&f, "4").await;

    let run = run(&f).await;
    assert_eq!(run["analyzed"], 1, "{run}");
    assert_eq!(run["alerts"], 0, "{run}");
    assert_eq!(inbox(&f).await.len(), 0);

    let items = news_list(&f).await;
    let analysis = &items[0]["analysis"];
    assert_eq!(analysis["impact"], 2, "{analysis}");
    assert_eq!(analysis["sentiment"], "negative");
}

#[tokio::test]
async fn a_portfolio_without_the_rule_is_not_read() {
    let f = fixture().await;
    story(&f, "Nokia wins a network order").await;

    let run = run(&f).await;

    assert_eq!(run["analyzed"], 0, "{run}");
    assert!(
        f.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
    );
}

#[tokio::test]
async fn an_answer_that_does_not_parse_is_skipped() {
    let f = fixture().await;
    *f.reply.lock().unwrap_or_else(PoisonError::into_inner) =
        "I cannot answer in JSON today.".to_owned();
    story(&f, "Nokia wins a network order").await;
    add_rule(&f, "4").await;

    let run = run(&f).await;

    assert_eq!(run["analyzed"], 0, "{run}");
    assert_eq!(inbox(&f).await.len(), 0);
    assert_eq!(news_list(&f).await[0]["analysis"], Value::Null);
    assert_eq!(
        f.seen.lock().unwrap_or_else(PoisonError::into_inner).len(),
        1
    );
}

#[tokio::test]
async fn a_spent_budget_stops_the_run() {
    let f = fixture().await;
    story(&f, "Nokia wins a network order").await;
    add_rule(&f, "4").await;
    let settings = f
        .app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "ai_cap_eur": "0.5" }))
        .send()
        .await;
    assert_eq!(settings.status, StatusCode::OK, "{:?}", settings.json());
    sqlx::query(
        "INSERT INTO ai_calls
            (at, user_id, provider, model, purpose, input_tokens, output_tokens, cost_eur,
             duration_ms, status, price_known)
         VALUES ('2026-11-25T09:00:00Z', NULL, 'openai', 'gpt-4.1', 'digest', 0, 0, '0.6',
                 0, 'ok', 1)",
    )
    .execute(&f.app.state.pool)
    .await
    .expect("an old spend");

    let run = run(&f).await;

    assert_eq!(run["analyzed"], 0, "{run}");
    assert_eq!(run["alerts"], 0, "{run}");
    assert_eq!(run["stopped"], true, "{run}");
    assert!(news_list(&f).await[0]["analysis"].is_null());
}

#[tokio::test]
async fn privacy_mode_keeps_the_euro_amount_out_of_the_prompt() {
    let f = fixture().await;
    story(&f, "Nokia wins a network order").await;
    add_rule(&f, "4").await;
    let privacy = f
        .app
        .call(axum::http::Method::PATCH, "/api/ai/privacy")
        .cookie(&f.cookie)
        .json(json!({ "enabled": true }))
        .send()
        .await;
    assert_eq!(privacy.status, StatusCode::OK, "{:?}", privacy.json());

    run(&f).await;

    let seen = f
        .seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    assert_eq!(seen.len(), 1);
    assert!(!seen[0].contains("600.00 EUR"), "{}", seen[0]);
    assert!(!seen[0].contains("EUR"), "{}", seen[0]);
    assert!(seen[0].contains('%'), "{}", seen[0]);
}

#[tokio::test]
async fn a_scheduled_run_follows_the_owners_privacy() {
    let f = fixture().await;
    story(&f, "Nokia wins a network order").await;
    add_rule(&f, "4").await;
    let privacy = f
        .app
        .call(axum::http::Method::PATCH, "/api/ai/privacy")
        .cookie(&f.cookie)
        .json(json!({ "enabled": true }))
        .send()
        .await;
    assert_eq!(privacy.status, StatusCode::OK, "{:?}", privacy.json());
    let portfolio = saffron_db::portfolios::get(&f.app.state.pool, f.portfolio)
        .await
        .expect("the portfolio")
        .expect("it exists");

    // The daily job has no user to keep a setting for; the portfolio owner's
    // setting is the one that decides.
    impact::run_portfolio(&f.app.state, &portfolio, None)
        .await
        .expect("the run");

    let seen = f
        .seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    assert_eq!(seen.len(), 1);
    assert!(!seen[0].contains("EUR"), "{}", seen[0]);
}

#[tokio::test]
async fn a_failing_answer_is_asked_again_after_a_day_and_then_left_alone() {
    let f = fixture().await;
    *f.reply.lock().unwrap_or_else(PoisonError::into_inner) =
        "I cannot answer in JSON today.".to_owned();
    story(&f, "Nokia wins a network order").await;
    add_rule(&f, "4").await;
    let portfolio = saffron_db::portfolios::get(&f.app.state.pool, f.portfolio)
        .await
        .expect("the portfolio")
        .expect("it exists");

    let first = impact::run_portfolio(&f.app.state, &portfolio, None)
        .await
        .expect("the first run");
    let same_day = impact::run_portfolio(&f.app.state, &portfolio, None)
        .await
        .expect("the second run");
    assert_eq!(first.analyzed, 0);
    assert_eq!(same_day.analyzed, 0);
    assert_eq!(
        f.seen.lock().unwrap_or_else(PoisonError::into_inner).len(),
        1,
        "a failed answer waits a day"
    );

    for _ in 0..2 {
        f.app.advance(jiff::SignedDuration::from_hours(25));
        impact::run_portfolio(&f.app.state, &portfolio, None)
            .await
            .expect("a retry");
    }
    f.app.advance(jiff::SignedDuration::from_hours(25));
    let given_up = impact::run_portfolio(&f.app.state, &portfolio, None)
        .await
        .expect("the last run");

    assert_eq!(given_up.analyzed, 0);
    assert_eq!(
        f.seen.lock().unwrap_or_else(PoisonError::into_inner).len(),
        3,
        "three tries, then the item is left alone"
    );
}

#[tokio::test]
async fn two_runs_at_once_read_the_item_once() {
    let f = fixture().await;
    story(&f, "Nokia wins a network order").await;
    add_rule(&f, "4").await;
    let portfolio = saffron_db::portfolios::get(&f.app.state.pool, f.portfolio)
        .await
        .expect("the portfolio")
        .expect("it exists");

    let (first, second) = tokio::join!(
        impact::run_portfolio(&f.app.state, &portfolio, None),
        impact::run_portfolio(&f.app.state, &portfolio, None),
    );

    let analyzed =
        first.expect("the first run").analyzed + second.expect("the second run").analyzed;
    assert_eq!(analyzed, 1);
    assert_eq!(
        f.seen.lock().unwrap_or_else(PoisonError::into_inner).len(),
        1
    );
}

#[tokio::test]
async fn a_reading_sends_its_stored_reply_budget() {
    let f = fixture().await;
    let saved = f
        .app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "ai_reply_budget_news": "900" }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    story(&f, "Nokia wins a network order").await;
    add_rule(&f, "4").await;

    run(&f).await;

    let seen = f
        .seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let body: Value = serde_json::from_str(&seen[0]).expect("the request body");
    assert_eq!(body["max_tokens"], json!(900));
}

async fn truncated(State(seen): State<Seen>, body: String) -> impl IntoResponse {
    seen.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(body);
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        r#"{"model":"gpt-4.1",
            "choices":[{"message":{"role":"assistant","content":""},"finish_reason":"length"}],
            "usage":{"prompt_tokens":100,"completion_tokens":50}}"#,
    )
}

#[tokio::test]
async fn a_truncated_reading_stops_the_batch_and_counts_an_attempt() {
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let reply: Reply = Arc::new(Mutex::new(String::new()));
    let base = serve(
        Router::new()
            .route("/chat/completions", post(truncated))
            .with_state(Arc::clone(&seen)),
    )
    .await;
    let f = fixture_against(&base, seen, reply).await;
    story(&f, "Nokia wins a network order").await;
    add_rule(&f, "4").await;

    let run = run(&f).await;

    assert_eq!(run["analyzed"], json!(0), "{run}");
    assert_eq!(run["stopped"], json!(true), "{run}");
    let attempts: i64 = sqlx::query_scalar("SELECT attempts FROM news_analysis_attempts")
        .fetch_one(&f.app.state.pool)
        .await
        .expect("the attempt is counted");
    assert_eq!(attempts, 1);
}
