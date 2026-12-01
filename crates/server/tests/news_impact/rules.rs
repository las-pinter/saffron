//! The run schedule, the rule boundary, and who may run the analysis.

use axum::http::StatusCode;
use saffron_server::news::impact;
use serde_json::json;

use crate::common;
use crate::support::{add_rule, fixture, story, try_rule};

#[tokio::test]
async fn the_daily_run_skips_portfolios_without_the_rule() {
    let f = fixture().await;
    story(&f, "Nokia wins a network order").await;

    let ticked = impact::tick(&f.app.state).await.expect("the tick");

    assert_eq!(ticked, (0, 0));
    let audited: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'news.impact'")
            .fetch_one(&f.app.state.pool)
            .await
            .expect("the audits");
    assert_eq!(audited, 0, "nothing ran, so nothing is audited");
}

#[tokio::test]
async fn the_daily_run_waits_until_six() {
    let f = fixture().await;
    story(&f, "Nokia wins a network order").await;
    add_rule(&f, "4").await;
    // The test clock starts at 12:00 UTC, 14:00 in Helsinki; ten hours back is
    // 04:00 local.
    f.app.advance(jiff::SignedDuration::from_hours(-10));

    let ticked = impact::tick(&f.app.state).await.expect("the tick");

    assert_eq!(ticked, (0, 0));
    assert!(
        f.seen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_empty()
    );
}

#[tokio::test]
async fn the_daily_run_reads_once_per_local_day() {
    let f = fixture().await;
    story(&f, "Nokia wins a network order").await;
    add_rule(&f, "4").await;

    let first = impact::tick(&f.app.state).await.expect("the first tick");
    story(&f, "Nokia raises its outlook").await;
    let second = impact::tick(&f.app.state).await.expect("the second tick");

    assert_eq!(first.0, 1, "{first:?}");
    assert_eq!(second.0, 0, "{second:?}");
}

#[tokio::test]
async fn the_rule_takes_a_whole_impact_from_one_to_five() {
    let f = fixture().await;

    for threshold in ["0", "6", "4.5"] {
        let reply = try_rule(&f, json!({ "kind": "news_impact", "threshold": threshold })).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{threshold}");
        assert_eq!(reply.json()["error"], "invalid_threshold", "{threshold}");
    }
    for threshold in ["1", "5"] {
        let reply = try_rule(&f, json!({ "kind": "news_impact", "threshold": threshold })).await;
        assert_eq!(reply.status, StatusCode::CREATED, "{threshold}");
        assert_eq!(reply.json()["threshold"], threshold);
    }
    let reply = try_rule(&f, json!({ "kind": "news_impact" })).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    assert_eq!(reply.json()["threshold"], "4");
}

#[tokio::test]
async fn a_viewer_cannot_run_the_analysis() {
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
    assert_eq!(shared.status, StatusCode::NO_CONTENT, "{:?}", shared.json());
    let login = f.app.login("member", common::USER_PASSWORD).await;
    let cookie = login.session_cookie().expect("the viewer's cookie");

    let reply = f
        .app
        .call(
            axum::http::Method::POST,
            &format!("/api/portfolios/{}/news/impact/run", f.portfolio),
        )
        .cookie(&cookie)
        .send()
        .await;

    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{:?}", reply.json());
}

#[tokio::test]
async fn an_archived_portfolio_cannot_run_the_analysis() {
    let f = fixture().await;
    let archived = f
        .app
        .call(
            axum::http::Method::POST,
            &format!("/api/portfolios/{}/archive", f.portfolio),
        )
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(archived.status, StatusCode::OK, "{:?}", archived.json());

    let reply = f
        .app
        .call(
            axum::http::Method::POST,
            &format!("/api/portfolios/{}/news/impact/run", f.portfolio),
        )
        .cookie(&f.cookie)
        .send()
        .await;

    assert_eq!(reply.status, StatusCode::CONFLICT, "{:?}", reply.json());
}

#[tokio::test]
async fn another_user_cannot_run_the_analysis() {
    let f = fixture().await;
    f.app.create_user(&f.cookie, "member").await;
    let login = f.app.login("member", common::USER_PASSWORD).await;
    let cookie = login.session_cookie().expect("the member's cookie");

    let reply = f
        .app
        .call(
            axum::http::Method::POST,
            &format!("/api/portfolios/{}/news/impact/run", f.portfolio),
        )
        .cookie(&cookie)
        .send()
        .await;

    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{:?}", reply.json());
}
