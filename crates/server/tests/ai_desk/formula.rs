//! The AI formula suggestion: the schema-only prompt, the checked expression,
//! the logged call, the cap, and the editor guard.

use axum::http::StatusCode;
use rust_decimal::Decimal;
use serde_json::{Value, json};

use crate::common::portfolio_steps::{share, sign_in};
use crate::support::{Fixture, answer, fixture, script, seen_bodies};

/// A scripted reply carrying one expression.
fn suggestion(expression: &str) -> Value {
    answer(
        &json!({
            "expression": expression,
            "explanation": "It watches the portfolio's holdings.",
            "assumptions": "Values are in the portfolio's base currency.",
        })
        .to_string(),
    )
}

async fn suggest(f: &Fixture, body: Value) -> crate::common::Reply {
    f.app
        .post(&format!("/api/portfolios/{}/formulas/suggest", f.portfolio))
        .cookie(&f.cookie)
        .json(body)
        .send()
        .await
}

fn ask_for() -> Value {
    json!({
        "request": "alert me when the portfolio holds anything",
        "scope": "portfolio",
        "format": "number",
    })
}

#[tokio::test]
async fn a_suggestion_returns_a_checked_expression() {
    let f = fixture().await;
    script(&f, vec![suggestion("portfolio.holdings_count > 0")]);

    let reply = suggest(&f, ask_for()).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let view = reply.json();
    assert_eq!(view["expression"], json!("portfolio.holdings_count > 0"));
    assert_eq!(
        view["explanation"],
        json!("It watches the portfolio's holdings.")
    );
    assert_eq!(
        view["assumptions"],
        json!("Values are in the portfolio's base currency.")
    );

    // The prompt carries the schema and the user's words, and no amounts.
    let bodies = seen_bodies(&f);
    assert_eq!(bodies.len(), 1, "{bodies:?}");
    let prompt = &bodies[0];
    for needle in [
        "portfolio.holdings_count",
        "round(number, places)",
        "portfolio.asset_class_weight(\\\"equity\\\")",
        "if(condition, then, else)",
        "boolean literals are true and false",
        "integer literal from 0 to 8",
        "under 2000 characters",
        "equity, bond, cash",
        "europe, north_america",
        "give zero for an unknown key",
        "drift function is unavailable when the key has no target",
    ] {
        assert!(prompt.contains(needle), "missing {needle:?} in {prompt}");
    }
    assert!(
        prompt.contains("alert me when the portfolio holds anything"),
        "{prompt}"
    );
    assert!(!prompt.contains("Nokia"), "{prompt}");
    assert!(!prompt.contains("1000"), "{prompt}");

    let (purpose, status, input, output, cost): (String, String, i64, i64, String) =
        sqlx::query_as(
            "SELECT purpose, status, input_tokens, output_tokens, cost_eur
             FROM ai_calls ORDER BY id DESC LIMIT 1",
        )
        .fetch_one(&f.app.state.pool)
        .await
        .expect("the call log");
    assert_eq!(purpose, "formula");
    assert_eq!(status, "ok");
    assert_eq!(input, 100);
    assert_eq!(output, 50);
    assert!(cost.parse::<Decimal>().expect("cost") > Decimal::ZERO);
}

#[tokio::test]
async fn an_empty_or_overlong_request_is_refused() {
    let f = fixture().await;
    script(&f, Vec::new());

    let empty = suggest(
        &f,
        json!({ "request": "   ", "scope": "portfolio", "format": "number" }),
    )
    .await;
    assert_eq!(empty.status, StatusCode::BAD_REQUEST, "{:?}", empty.json());
    assert_eq!(empty.json()["error"], json!("invalid_request"));

    let long = suggest(
        &f,
        json!({ "request": "x".repeat(2_001), "scope": "portfolio", "format": "number" }),
    )
    .await;
    assert_eq!(long.status, StatusCode::BAD_REQUEST, "{:?}", long.json());
    assert_eq!(long.json()["error"], json!("invalid_request"));
    assert!(seen_bodies(&f).is_empty(), "no provider call was made");
}

#[tokio::test]
async fn a_holding_request_gets_the_holding_schema() {
    let f = fixture().await;
    script(&f, vec![suggestion("holding.quantity > 0")]);

    let reply = suggest(
        &f,
        json!({
            "request": "alert me when I hold anything",
            "scope": "holding",
            "format": "number",
        }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(reply.json()["expression"], json!("holding.quantity > 0"));

    let bodies = seen_bodies(&f);
    let prompt = &bodies[0];
    assert!(prompt.contains("holding.quantity"), "{prompt}");
    assert!(prompt.contains("abs(number)"), "{prompt}");
    assert!(!prompt.contains("portfolio.total_value"), "{prompt}");
    assert!(!prompt.contains("portfolio.max_weight"), "{prompt}");
}

#[tokio::test]
async fn a_reply_without_the_optional_texts_still_suggests() {
    let f = fixture().await;
    script(
        &f,
        vec![answer(r#"{"expression": "portfolio.holdings_count > 0"}"#)],
    );

    let reply = suggest(&f, ask_for()).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(
        reply.json()["expression"],
        json!("portfolio.holdings_count > 0")
    );
    assert_eq!(reply.json()["explanation"], json!(""));
    assert_eq!(reply.json()["assumptions"], json!(""));
}

#[tokio::test]
async fn a_suggestion_uses_the_stored_reply_budget() {
    let f = fixture().await;
    script(&f, vec![suggestion("portfolio.holdings_count > 0")]);
    let saved = f
        .app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "ai_reply_budget_formula": "900" }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());

    let reply = suggest(&f, ask_for()).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let bodies = seen_bodies(&f);
    assert!(
        bodies[0].contains("\"max_tokens\":900"),
        "the stored budget is sent: {}",
        bodies[0]
    );
}

#[tokio::test]
async fn an_unusable_expression_is_unprocessable() {
    let f = fixture().await;
    script(&f, vec![suggestion("portfolio.nope > 1")]);

    let reply = suggest(&f, ask_for()).await;
    assert_eq!(
        reply.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{:?}",
        reply.json()
    );
    assert_eq!(reply.json()["error"], json!("unknown_field"));
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM formulas")
        .fetch_one(&f.app.state.pool)
        .await
        .expect("formulas");
    assert_eq!(stored, 0, "nothing is saved for the user to confirm");
}

#[tokio::test]
async fn an_unreadable_reply_is_a_bad_gateway() {
    let f = fixture().await;
    script(&f, vec![answer("I cannot help with that.")]);

    let reply = suggest(&f, ask_for()).await;
    assert_eq!(reply.status, StatusCode::BAD_GATEWAY, "{:?}", reply.json());
    assert_eq!(reply.json()["error"], json!("ai_invalid_reply"));
}

#[tokio::test]
async fn a_suggestion_respects_the_monthly_cap() {
    let f = fixture().await;
    script(&f, vec![suggestion("portfolio.holdings_count > 0")]);
    let saved = f
        .app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "ai_cap_eur": "0" }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());

    let reply = suggest(&f, ask_for()).await;
    assert_eq!(
        reply.status,
        StatusCode::PAYMENT_REQUIRED,
        "{:?}",
        reply.json()
    );
    assert_eq!(reply.json()["error"], json!("ai_cap_reached"));
    assert!(seen_bodies(&f).is_empty(), "the cap stops the call");
    let (status, error): (String, String) =
        sqlx::query_as("SELECT status, error_code FROM ai_calls ORDER BY id DESC LIMIT 1")
            .fetch_one(&f.app.state.pool)
            .await
            .expect("the refused row");
    assert_eq!(status, "refused");
    assert_eq!(error, "ai_cap_reached");
}

#[tokio::test]
async fn only_an_editor_asks_for_a_suggestion() {
    let f = fixture().await;
    f.app.create_user(&f.cookie, "member").await;
    let shared = share(&f.app, &f.cookie, &json!(f.portfolio), "member", "viewer").await;
    assert!(shared.status.is_success(), "{:?}", shared.json());
    let member = sign_in(&f.app, "member").await;

    let reply = f
        .app
        .post(&format!("/api/portfolios/{}/formulas/suggest", f.portfolio))
        .cookie(&member)
        .json(ask_for())
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{:?}", reply.json());
}
