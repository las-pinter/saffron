//! The call prompt: what it carries, the privacy form, and the answer handling.

use std::sync::PoisonError;

use axum::http::StatusCode;
use serde_json::json;

use crate::support::{ask, ask_instrument, call_answer, fixture, price, seen_bodies};

#[tokio::test]
async fn the_prompt_carries_the_price_changes_and_the_benchmark() {
    let f = fixture().await;

    ask(&f).await;

    let body = &seen_bodies(&f)[0];
    assert!(body.contains("Price: 60.00 EUR"), "{body}");
    assert!(body.contains("Change over 1 month: +20.0%"), "{body}");
    assert!(body.contains("Benchmark: World"), "{body}");
    assert!(body.contains("The portfolio:"), "{body}");
    assert!(body.contains("- Nokia: 600.00 EUR"), "{body}");
}

#[tokio::test]
async fn privacy_mode_keeps_the_portfolio_amount_out_of_the_prompt() {
    let f = fixture().await;
    let privacy = f
        .app
        .call(axum::http::Method::PATCH, "/api/ai/privacy")
        .cookie(&f.cookie)
        .json(json!({ "enabled": true }))
        .send()
        .await;
    assert_eq!(privacy.status, StatusCode::OK, "{:?}", privacy.json());

    ask(&f).await;

    let body = &seen_bodies(&f)[0];
    assert!(!body.contains("600.00"), "{body}");
    assert!(body.contains("- Nokia: 54.5% of the portfolio"), "{body}");
}

#[tokio::test]
async fn an_unreadable_answer_is_asked_twice_then_dropped() {
    let f = fixture().await;
    *f.replies.lock().unwrap_or_else(PoisonError::into_inner) = vec!["not a call".to_owned()];

    let reply = ask(&f).await;

    assert_eq!(reply.status, StatusCode::BAD_GATEWAY, "{:?}", reply.json());
    assert_eq!(
        reply.json()["error"],
        "call_unreadable",
        "{:?}",
        reply.json()
    );
    assert_eq!(seen_bodies(&f).len(), 2, "asked once more, then dropped");
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM calls")
        .fetch_one(&f.app.state.pool)
        .await
        .expect("count");
    assert_eq!(stored, 0);
    let dropped: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ai_calls WHERE error_code = 'call_unreadable'")
            .fetch_one(&f.app.state.pool)
            .await
            .expect("count");
    assert_eq!(dropped, 1, "the dropped answer is logged");
}

#[tokio::test]
async fn a_failed_first_answer_is_asked_again() {
    let f = fixture().await;
    *f.replies.lock().unwrap_or_else(PoisonError::into_inner) =
        vec!["not a call".to_owned(), call_answer()];

    let reply = ask(&f).await;

    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    assert_eq!(seen_bodies(&f).len(), 2);
}

#[tokio::test]
async fn a_spent_budget_refuses_the_call() {
    let f = fixture().await;
    let capped = f
        .app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "ai_cap_eur": "0" }))
        .send()
        .await;
    assert_eq!(capped.status, StatusCode::OK, "{:?}", capped.json());

    let reply = ask(&f).await;

    assert_eq!(
        reply.status,
        StatusCode::PAYMENT_REQUIRED,
        "{:?}",
        reply.json()
    );
    assert_eq!(
        reply.json()["error"],
        "ai_cap_reached",
        "{:?}",
        reply.json()
    );
}

#[tokio::test]
async fn an_unheld_instrument_can_be_called() {
    let f = fixture().await;
    let watched = saffron_db::instruments::create(
        &f.app.state.pool,
        saffron_db::instruments::NewInstrument {
            kind: saffron_core::instrument::InstrumentKind::Stock,
            name: "Watched",
            isin: None,
            currency: "EUR",
        },
        saffron_db::instruments::NewListing {
            provider: "yahoo",
            symbol: "WATCH.HE",
            exchange: Some("Helsinki"),
            currency: "EUR",
            timezone: Some("Europe/Helsinki"),
        },
        "2026-11-20T09:00:00Z".parse().expect("time"),
    )
    .await
    .expect("the watched instrument");
    price(&f.app, watched, "2026-11-25", "10").await;

    let reply = ask_instrument(&f, watched).await;

    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    assert!(
        seen_bodies(&f)[0].contains("You do not hold this instrument."),
        "{:?}",
        seen_bodies(&f)[0]
    );
}

#[tokio::test]
async fn a_same_named_instrument_is_not_reported_as_held() {
    let f = fixture().await;
    let other = saffron_db::instruments::create(
        &f.app.state.pool,
        saffron_db::instruments::NewInstrument {
            kind: saffron_core::instrument::InstrumentKind::Stock,
            name: "Nokia",
            isin: None,
            currency: "EUR",
        },
        saffron_db::instruments::NewListing {
            provider: "yahoo",
            symbol: "NOKIA.SE",
            exchange: Some("Stockholm"),
            currency: "EUR",
            timezone: Some("Europe/Stockholm"),
        },
        "2026-11-20T09:00:00Z".parse().expect("time"),
    )
    .await
    .expect("the second Nokia");
    price(&f.app, other, "2026-11-25", "5").await;

    let reply = ask_instrument(&f, other).await;

    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    assert!(
        seen_bodies(&f)[0].contains("You do not hold this instrument."),
        "{:?}",
        seen_bodies(&f)[0]
    );
}
