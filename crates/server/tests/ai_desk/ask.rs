//! The ask box: the tool loop, its budget, and the refusals.

use axum::http::StatusCode;
use serde_json::json;

use crate::support::{answer, ask, fixture, script, seen_bodies, tool_call};

#[tokio::test]
async fn an_ask_is_answered_with_the_tools() {
    let f = fixture().await;
    script(
        &f,
        vec![
            tool_call("portfolio_summary", &json!({ "portfolio_id": f.portfolio })),
            answer("You hold 600 EUR of Nokia."),
        ],
    );

    let reply = ask(&f, "How much Nokia do I hold?").await;

    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(reply.json()["answer"], "You hold 600 EUR of Nokia.");
    assert_eq!(reply.json()["tools"], json!(["portfolio_summary"]));
    assert_eq!(seen_bodies(&f).len(), 2);
    assert!(
        seen_bodies(&f)[1].contains("tool_call_id"),
        "{:?}",
        seen_bodies(&f)[1]
    );
    let first: serde_json::Value =
        serde_json::from_str(&seen_bodies(&f)[0]).expect("the request body");
    assert_eq!(
        first["tools"][0]["function"]["parameters"]["type"],
        json!("object"),
        "the provider receives the schema itself: {first}"
    );
}

#[tokio::test]
async fn the_tool_budget_stops_the_loop() {
    let f = fixture().await;
    let calls: Vec<serde_json::Value> = (0..2)
        .map(|_| {
            json!({
                "tool_calls": (0..3).map(|index| json!({
                    "id": format!("call-{index}"),
                    "type": "function",
                    "function": {
                        "name": "portfolio_summary",
                        "arguments": json!({ "portfolio_id": f.portfolio }).to_string(),
                    },
                })).collect::<Vec<_>>(),
            })
        })
        .chain(std::iter::once(answer("Answered from the six calls.")))
        .collect();
    script(&f, calls);

    let reply = ask(&f, "Loop forever?").await;

    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(reply.json()["tools"].as_array().expect("tools").len(), 6);
    assert_eq!(
        seen_bodies(&f).len(),
        3,
        "two tool rounds and one final answer"
    );
    assert!(
        !seen_bodies(&f)[2].contains("\"tools\":"),
        "a spent budget asks for no more: {}",
        seen_bodies(&f)[2]
    );
    let last: serde_json::Value =
        serde_json::from_str(&seen_bodies(&f)[2]).expect("the closing body");
    assert_eq!(
        last["messages"]
            .as_array()
            .expect("messages")
            .last()
            .expect("a last")["role"],
        json!("tool"),
        "the closing instruction rides in the system prompt, not in a user turn: {last}"
    );
    assert!(
        last["messages"][0]["content"]
            .as_str()
            .expect("the system prompt")
            .contains("Answer now"),
        "{last}"
    );
}

#[tokio::test]
async fn a_tool_refusal_is_reported_back_to_the_model() {
    let f = fixture().await;
    script(
        &f,
        vec![
            tool_call("nonexistent", &json!({})),
            answer("I could not read that."),
        ],
    );

    let reply = ask(&f, "Use a broken tool.").await;

    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(reply.json()["tools"], json!(["nonexistent"]));
    assert!(
        seen_bodies(&f)[1].contains("unknown_tool"),
        "{:?}",
        seen_bodies(&f)[1]
    );
}

#[tokio::test]
async fn privacy_mode_refuses_the_ask() {
    let f = fixture().await;
    let privacy = f
        .app
        .call(axum::http::Method::PATCH, "/api/ai/privacy")
        .cookie(&f.cookie)
        .json(json!({ "enabled": true }))
        .send()
        .await;
    assert_eq!(privacy.status, StatusCode::OK);

    let reply = ask(&f, "How much do I hold?").await;

    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{:?}", reply.json());
    assert_eq!(reply.json()["error"], "ask_private", "{:?}", reply.json());
    assert_eq!(seen_bodies(&f).len(), 0);
}

#[tokio::test]
async fn an_empty_question_is_refused() {
    let f = fixture().await;

    let reply = ask(&f, "   ").await;

    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{:?}", reply.json());
    assert_eq!(reply.json()["error"], "invalid_question");
}

#[tokio::test]
async fn a_blank_answer_is_refused() {
    let f = fixture().await;
    script(&f, vec![answer("   ")]);

    let reply = ask(&f, "How much do I hold?").await;

    assert_eq!(reply.status, StatusCode::BAD_GATEWAY, "{:?}", reply.json());
    assert_eq!(
        reply.json()["error"],
        "ai_invalid_reply",
        "{:?}",
        reply.json()
    );
}

#[tokio::test]
async fn a_tool_outside_the_portfolio_is_refused() {
    let f = fixture().await;
    let other = crate::common::portfolio_steps::portfolio(&f.app, &f.cookie, "Cabin")
        .await
        .as_i64()
        .expect("the other portfolio");
    script(
        &f,
        vec![
            tool_call("portfolio_summary", &json!({ "portfolio_id": other })),
            answer("I can only read this portfolio."),
        ],
    );

    let reply = ask(&f, "How much do I hold?").await;

    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert!(
        seen_bodies(&f)[1].contains("may read only portfolio"),
        "{:?}",
        seen_bodies(&f)[1]
    );
}

#[tokio::test]
async fn another_user_cannot_ask() {
    let f = fixture().await;
    f.app.create_user(&f.cookie, "stranger").await;
    let stranger = f
        .app
        .login("stranger", crate::common::USER_PASSWORD)
        .await
        .session_cookie()
        .expect("a session");

    let reply = f
        .app
        .call(
            axum::http::Method::POST,
            &format!("/api/portfolios/{}/ask", f.portfolio),
        )
        .cookie(&stranger)
        .json(json!({ "question": "How much do I hold?" }))
        .send()
        .await;

    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{:?}", reply.json());
}

#[tokio::test]
async fn an_ask_sends_its_stored_reply_budget() {
    let f = fixture().await;
    let saved = f
        .app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "ai_reply_budget_ask": "1900" }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    script(&f, vec![answer("A short answer.")]);

    ask(&f, "How much Nokia do I hold?").await;

    let body: serde_json::Value =
        serde_json::from_str(&seen_bodies(&f)[0]).expect("the request body");
    assert_eq!(body["max_tokens"], json!(1900));
}
