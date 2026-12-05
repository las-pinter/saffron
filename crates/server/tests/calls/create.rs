//! AI calls: the stored call, the prompt, and the refusals.

use axum::http::StatusCode;
use serde_json::json;

use crate::support::{ask, ask_instrument, fixture, price, seen_bodies, track};

#[tokio::test]
async fn a_call_is_stored_with_the_price_it_saw() {
    let f = fixture().await;

    let reply = ask(&f).await;

    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    let call = reply.json();
    assert_eq!(call["direction"], "buy", "{call}");
    assert_eq!(call["confidence"], "high", "{call}");
    assert_eq!(call["price"], "60", "{call}");
    assert_eq!(call["price_date"], "2026-11-25", "{call}");
    assert_eq!(call["benchmark_price"], "100", "{call}");
    assert_eq!(call["benchmark_name"], "World", "{call}");
    assert_eq!(call["reasons"][0], "Beats the benchmark", "{call}");
    assert_eq!(call["scores"], json!([]), "{call}");

    let record = track(&f).await;
    assert_eq!(record["calls"].as_array().expect("calls").len(), 1);
    assert_eq!(record["calibration"].as_array().expect("bands").len(), 3);
    assert_eq!(record["calibration"][2]["scored"], 0, "{record}");
}

#[tokio::test]
async fn a_second_call_today_is_refused() {
    let f = fixture().await;
    ask(&f).await;

    let second = ask(&f).await;

    assert_eq!(second.status, StatusCode::CONFLICT, "{:?}", second.json());
    assert_eq!(second.json()["error"], "call_exists", "{:?}", second.json());
    assert_eq!(seen_bodies(&f).len(), 1, "a refused call spends nothing");
}

#[tokio::test]
async fn a_call_on_the_next_day_is_allowed() {
    let f = fixture().await;
    ask(&f).await;
    f.app.advance(jiff::SignedDuration::from_hours(25));
    let cookie = f
        .app
        .login("admin", crate::common::ADMIN_PASSWORD)
        .await
        .session_cookie()
        .expect("a fresh session");
    let next = f
        .app
        .call(
            axum::http::Method::POST,
            &format!(
                "/api/portfolios/{}/instruments/{}/call",
                f.portfolio, f.nokia
            ),
        )
        .cookie(&cookie)
        .send()
        .await;

    assert_eq!(next.status, StatusCode::CREATED, "{:?}", next.json());
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM calls")
        .fetch_one(&f.app.state.pool)
        .await
        .expect("count");
    assert_eq!(stored, 2);
}

#[tokio::test]
async fn an_instrument_without_a_price_cannot_be_called() {
    let f = fixture().await;
    let unpriced = saffron_db::instruments::create(
        &f.app.state.pool,
        saffron_db::instruments::NewInstrument {
            kind: saffron_core::instrument::InstrumentKind::Stock,
            name: "Unpriced",
            isin: None,
            currency: "EUR",
        },
        saffron_db::instruments::NewListing {
            provider: "yahoo",
            symbol: "NONE.HE",
            exchange: Some("Helsinki"),
            currency: "EUR",
            timezone: None,
        },
        "2026-11-20T09:00:00Z".parse().expect("time"),
    )
    .await
    .expect("the instrument");

    let reply = ask_instrument(&f, unpriced).await;

    assert_eq!(reply.status, StatusCode::CONFLICT, "{:?}", reply.json());
    assert_eq!(reply.json()["error"], "call_no_price", "{:?}", reply.json());
}

#[tokio::test]
async fn a_portfolio_without_a_benchmark_cannot_be_called() {
    let f = fixture().await;
    let cleared = f
        .app
        .call(
            axum::http::Method::PUT,
            &format!("/api/portfolios/{}/benchmark", f.portfolio),
        )
        .cookie(&f.cookie)
        .json(json!({ "instrument_id": null }))
        .send()
        .await;
    assert_eq!(cleared.status, StatusCode::OK, "{:?}", cleared.json());

    let reply = ask(&f).await;

    assert_eq!(reply.status, StatusCode::CONFLICT, "{:?}", reply.json());
    assert_eq!(
        reply.json()["error"],
        "call_no_benchmark",
        "{:?}",
        reply.json()
    );
}

#[tokio::test]
async fn an_unknown_instrument_is_not_found() {
    let f = fixture().await;

    let reply = ask_instrument(&f, 999_999).await;

    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{:?}", reply.json());
}

#[tokio::test]
async fn another_user_cannot_call() {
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
            &format!(
                "/api/portfolios/{}/instruments/{}/call",
                f.portfolio, f.nokia
            ),
        )
        .cookie(&stranger)
        .send()
        .await;

    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{:?}", reply.json());
}

#[tokio::test]
async fn a_viewer_reads_the_track_record_but_cannot_call() {
    let f = fixture().await;
    ask(&f).await;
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
    let member = f
        .app
        .login("member", crate::common::USER_PASSWORD)
        .await
        .session_cookie()
        .expect("a session");

    let write = f
        .app
        .call(
            axum::http::Method::POST,
            &format!(
                "/api/portfolios/{}/instruments/{}/call",
                f.portfolio, f.nokia
            ),
        )
        .cookie(&member)
        .send()
        .await;
    let read = f
        .app
        .get(&format!("/api/portfolios/{}/calls", f.portfolio))
        .cookie(&member)
        .send()
        .await;

    assert_eq!(write.status, StatusCode::FORBIDDEN, "{:?}", write.json());
    assert_eq!(read.status, StatusCode::OK, "{:?}", read.json());
}

#[tokio::test]
async fn an_archived_portfolio_cannot_be_called() {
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

    let reply = ask(&f).await;

    assert_eq!(reply.status, StatusCode::CONFLICT, "{:?}", reply.json());
}

#[tokio::test]
async fn a_cleared_benchmark_uses_the_default() {
    let f = fixture().await;
    let cleared = f
        .app
        .call(
            axum::http::Method::PUT,
            &format!("/api/portfolios/{}/benchmark", f.portfolio),
        )
        .cookie(&f.cookie)
        .json(json!({ "instrument_id": null }))
        .send()
        .await;
    assert_eq!(cleared.status, StatusCode::OK, "{:?}", cleared.json());
    let default = saffron_db::instruments::create(
        &f.app.state.pool,
        saffron_db::instruments::NewInstrument {
            kind: saffron_core::instrument::InstrumentKind::Etf,
            name: "World default",
            isin: Some("IE00B4L5Y983"),
            currency: "EUR",
        },
        saffron_db::instruments::NewListing {
            provider: "yahoo",
            symbol: "IWDW.DE",
            exchange: Some("Xetra"),
            currency: "EUR",
            timezone: Some("Europe/Berlin"),
        },
        "2026-11-20T09:00:00Z".parse().expect("time"),
    )
    .await
    .expect("the default benchmark");
    price(&f.app, default, "2026-11-25", "100").await;

    let reply = ask(&f).await;

    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    assert_eq!(reply.json()["benchmark_name"], "World default");
}

#[tokio::test]
async fn two_calls_at_once_spend_once() {
    let f = fixture().await;

    let (first, second) = tokio::join!(ask(&f), ask(&f));

    let statuses = [first.status, second.status];
    assert!(statuses.contains(&StatusCode::CREATED), "{statuses:?}");
    assert!(statuses.contains(&StatusCode::CONFLICT), "{statuses:?}");
    assert_eq!(seen_bodies(&f).len(), 1, "only one request is spent");
}

#[tokio::test]
async fn a_chosen_benchmark_without_a_price_falls_back_to_the_default() {
    let f = fixture().await;
    let unpriced = saffron_db::instruments::create(
        &f.app.state.pool,
        saffron_db::instruments::NewInstrument {
            kind: saffron_core::instrument::InstrumentKind::Etf,
            name: "Unpriced benchmark",
            isin: None,
            currency: "EUR",
        },
        saffron_db::instruments::NewListing {
            provider: "yahoo",
            symbol: "NONE.DE",
            exchange: Some("Xetra"),
            currency: "EUR",
            timezone: None,
        },
        "2026-11-20T09:00:00Z".parse().expect("time"),
    )
    .await
    .expect("the unpriced benchmark");
    let chosen = f
        .app
        .call(
            axum::http::Method::PUT,
            &format!("/api/portfolios/{}/benchmark", f.portfolio),
        )
        .cookie(&f.cookie)
        .json(json!({ "instrument_id": unpriced }))
        .send()
        .await;
    assert_eq!(chosen.status, StatusCode::OK, "{:?}", chosen.json());
    let default = saffron_db::instruments::create(
        &f.app.state.pool,
        saffron_db::instruments::NewInstrument {
            kind: saffron_core::instrument::InstrumentKind::Etf,
            name: "World default",
            isin: Some("IE00B4L5Y983"),
            currency: "EUR",
        },
        saffron_db::instruments::NewListing {
            provider: "yahoo",
            symbol: "IWDW.DE",
            exchange: Some("Xetra"),
            currency: "EUR",
            timezone: Some("Europe/Berlin"),
        },
        "2026-11-20T09:00:00Z".parse().expect("time"),
    )
    .await
    .expect("the default benchmark");
    price(&f.app, default, "2026-11-25", "100").await;

    let reply = ask(&f).await;

    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    assert_eq!(reply.json()["benchmark_name"], "World default");
}

#[tokio::test]
async fn the_benchmark_cannot_be_called() {
    let f = fixture().await;

    let reply = ask_instrument(&f, f.world).await;

    assert_eq!(reply.status, StatusCode::CONFLICT, "{:?}", reply.json());
    assert_eq!(
        reply.json()["error"],
        "call_benchmark",
        "{:?}",
        reply.json()
    );
    assert_eq!(seen_bodies(&f).len(), 0, "nothing is spent");
}

#[tokio::test]
async fn a_call_sends_its_stored_reply_budget() {
    let f = fixture().await;
    let saved = f
        .app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "ai_reply_budget_call": "1500" }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());

    ask(&f).await;

    let body: serde_json::Value =
        serde_json::from_str(&seen_bodies(&f)[0]).expect("the request body");
    assert_eq!(body["max_tokens"], json!(1500));
}
