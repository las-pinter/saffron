//! Holding reasons over HTTP: written, edited, marked broken with its day, and
//! restored.

mod common;

use axum::http::{Method, StatusCode};
use common::{
    book_steps,
    instrument_steps::{Market, market},
    portfolio_steps::{Household, household, portfolio, share},
};
use saffron_core::instrument::InstrumentKind;
use serde_json::{Value, json};

/// `GET /api/portfolios/{id}/instruments/{instrument}/reason`.
async fn read(market: &Market, portfolio: &Value, instrument: i64) -> Value {
    let reply = market
        .app
        .get(&format!(
            "/api/portfolios/{}/instruments/{instrument}/reason",
            portfolio.as_i64().expect("portfolio id")
        ))
        .cookie(&market.admin)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());
    reply.json()
}

/// `PUT` the reason of `instrument`.
async fn write(market: &Market, portfolio: &Value, instrument: i64, body: Value) -> common::Reply {
    write_as(market, &market.admin, portfolio, instrument, body).await
}

/// `PUT` the reason as the session in `cookie`.
async fn write_as(
    market: &Market,
    cookie: &str,
    portfolio: &Value,
    instrument: i64,
    body: Value,
) -> common::Reply {
    market
        .app
        .call(
            Method::PUT,
            &format!(
                "/api/portfolios/{}/instruments/{instrument}/reason",
                portfolio.as_i64().expect("portfolio id")
            ),
        )
        .cookie(cookie)
        .json(body)
        .send()
        .await
}

/// A portfolio holding one stock.
async fn fixture() -> (Market, Value, i64) {
    let market = market().await;
    let portfolio = portfolio(&market.app, &market.admin, "Main").await;
    let stock = book_steps::instrument(&market.app, "Nokia", InstrumentKind::Stock, "EUR").await;
    (market, portfolio, stock)
}

#[tokio::test]
async fn a_reason_is_written_edited_and_marked_broken_with_its_day() {
    let (market, portfolio, stock) = fixture().await;
    // A holding with no reason answers an empty one, so the page shows the
    // editor rather than an error.
    let empty = read(&market, &portfolio, stock).await;
    assert_eq!(empty["instrument_id"], json!(stock));
    assert_eq!(empty["reason"], Value::Null, "{empty}");
    assert_eq!(empty["broken_at"], Value::Null);

    let reply = write(
        &market,
        &portfolio,
        stock,
        json!({ "reason": "  A cheap stake in the network business.  ", "broken": false }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());
    let saved = reply.json();
    // The text is trimmed and stored with the day it was written.
    assert_eq!(saved["reason"], "A cheap stake in the network business.");
    assert_eq!(saved["broken_at"], Value::Null);
    assert!(saved["updated_at"].is_string(), "{saved}");
    assert_eq!(
        read(&market, &portfolio, stock).await["reason"],
        saved["reason"]
    );

    // Marking broken keeps the day.
    let broken = write(
        &market,
        &portfolio,
        stock,
        json!({ "reason": saved["reason"], "broken": true }),
    )
    .await
    .json();
    assert_eq!(broken["broken_at"], "2026-11-25", "{broken}");

    // A day later, editing the words of a broken reason keeps the day it was
    // marked. The session does not survive the jump, so sign in again.
    market.app.advance(jiff::SignedDuration::from_hours(13));
    let admin = market
        .app
        .login("admin", common::ADMIN_PASSWORD)
        .await
        .session_cookie()
        .expect("a session cookie");
    let edited = write_as(
        &market,
        &admin,
        &portfolio,
        stock,
        json!({ "reason": "Prices fell for a reason.", "broken": true }),
    )
    .await
    .json();
    assert_eq!(edited["reason"], "Prices fell for a reason.");
    assert_eq!(edited["broken_at"], "2026-11-25", "{edited}");

    // Each write is audited, naming the instrument and the mark rather than the
    // words.
    let audited: Vec<(String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT action, target, detail FROM audit_log WHERE action LIKE 'portfolio.holding_reason%' \
         ORDER BY id",
    )
    .fetch_all(&market.app.state.pool)
    .await
    .expect("the audit rows");
    assert_eq!(audited.len(), 3, "{audited:?}");
    assert_eq!(audited[0].0, "portfolio.holding_reason");
    assert_eq!(audited[0].1.as_deref(), Some("Main"));
    let detail = audited[0].2.clone().expect("a detail");
    assert!(detail.contains("\"instrument_id\":"), "{detail}");
    assert!(detail.contains("\"broken_at\":null"), "{detail}");
    assert!(!detail.contains("cheap stake"), "{detail}");
    assert!(
        audited[1]
            .2
            .as_deref()
            .unwrap_or_default()
            .contains("2026-11-25")
    );

    // Restoring clears the day, not the text.
    let restored = write_as(
        &market,
        &admin,
        &portfolio,
        stock,
        json!({ "reason": "Prices fell for a reason.", "broken": false }),
    )
    .await
    .json();
    assert_eq!(restored["broken_at"], Value::Null, "{restored}");
    assert_eq!(restored["reason"], "Prices fell for a reason.");
}

#[tokio::test]
async fn a_reason_can_be_removed() {
    let (market, portfolio, stock) = fixture().await;
    let path = format!(
        "/api/portfolios/{}/instruments/{stock}/reason",
        portfolio.as_i64().expect("portfolio id")
    );
    let saved = write(
        &market,
        &portfolio,
        stock,
        json!({ "reason": "Bought for the dividend." }),
    )
    .await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.json());

    let removed = market
        .app
        .call(Method::DELETE, &path)
        .cookie(&market.admin)
        .send()
        .await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT, "{}", removed.json());
    let cleared: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'portfolio.holding_reason_clear'",
    )
    .fetch_one(&market.app.state.pool)
    .await
    .expect("the audit row");
    assert_eq!(cleared, 1);
    assert_eq!(
        read(&market, &portfolio, stock).await["reason"],
        Value::Null
    );
    // Removing it again finds nothing.
    let again = market
        .app
        .call(Method::DELETE, &path)
        .cookie(&market.admin)
        .send()
        .await;
    assert_eq!(again.status, StatusCode::NOT_FOUND, "{}", again.json());
}

#[tokio::test]
async fn a_blank_or_over_long_reason_is_refused() {
    let (market, portfolio, stock) = fixture().await;
    let reply = write(&market, &portfolio, stock, json!({ "reason": "   " })).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.json());
    assert_eq!(reply.json()["error"], "invalid_reason");

    let long = "a".repeat(1001);
    let reply = write(&market, &portfolio, stock, json!({ "reason": long })).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.json());

    // A field that is not one of the two is refused, not ignored.
    let reply = write(
        &market,
        &portfolio,
        stock,
        json!({ "reason": "ok", "why": "because" }),
    )
    .await;
    assert_eq!(
        reply.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        reply.json()
    );
    // An instrument the installation does not know is not a holding.
    let reply = write(&market, &portfolio, 999, json!({ "reason": "a ghost" })).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.json());
    // Nothing was stored by any of the refusals.
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM holding_reasons")
        .fetch_one(&market.app.state.pool)
        .await
        .expect("count");
    assert_eq!(stored, 0);
}

#[tokio::test]
async fn a_viewer_reads_the_reason_but_may_not_change_it() {
    let Household { app, admin, member } = household().await;
    let portfolio = portfolio(&app, &admin, "Home").await;
    share(&app, &admin, &portfolio, "member", "viewer").await;
    let stock = book_steps::instrument(&app, "Nokia", InstrumentKind::Stock, "EUR").await;
    let path = format!("/api/portfolios/{portfolio}/instruments/{stock}/reason");
    let saved = app
        .call(Method::PUT, &path)
        .cookie(&admin)
        .json(json!({ "reason": "For the dividend." }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.json());

    let read = app.get(&path).cookie(&member).send().await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.json());
    assert_eq!(read.json()["reason"], "For the dividend.");

    let write = app
        .call(Method::PUT, &path)
        .cookie(&member)
        .json(json!({ "reason": "Mine now." }))
        .send()
        .await;
    assert_eq!(write.status, StatusCode::FORBIDDEN, "{}", write.json());
    let removed = app.call(Method::DELETE, &path).cookie(&member).send().await;
    assert_eq!(removed.status, StatusCode::FORBIDDEN, "{}", removed.json());
}

#[tokio::test]
async fn a_reason_belongs_to_the_portfolio() {
    let (market, home, stock) = fixture().await;
    let other = common::portfolio_steps::portfolio(&market.app, &market.admin, "Other").await;
    write(&market, &home, stock, json!({ "reason": "This one." })).await;

    // The same instrument in another portfolio has its own decision.
    assert_eq!(read(&market, &other, stock).await["reason"], Value::Null);
}
