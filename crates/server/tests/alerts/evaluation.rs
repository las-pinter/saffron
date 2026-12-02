//! One rule of each kind, the cooldown, and the disabled and deleted rules.

use crate::support::*;

#[tokio::test]
async fn a_price_above_rule_fires_when_the_close_passes_it() {
    let f = growth().await;
    rule(
        &f,
        json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "58" }),
    )
    .await;

    let fired = run(&f).await;

    assert_eq!(fired.len(), 1, "{fired:?}");
    assert_eq!(fired[0]["kind"], json!("price_above"));
    assert_eq!(fired[0]["instrument_id"], json!(f.stock));
    assert_eq!(fired[0]["value"], json!("60"));
    assert_eq!(fired[0]["threshold"], json!("58"));
    assert_eq!(fired[0]["read_at"], Value::Null);
}

#[tokio::test]
async fn a_price_below_rule_fires_when_the_close_falls_under_it() {
    let f = growth().await;
    rule(
        &f,
        json!({ "kind": "price_below", "instrument_id": f.stock, "threshold": "65" }),
    )
    .await;

    let fired = run(&f).await;

    assert_eq!(fired.len(), 1, "{fired:?}");
    assert_eq!(fired[0]["kind"], json!("price_below"));
    assert_eq!(fired[0]["value"], json!("60"));
}

#[tokio::test]
async fn a_daily_move_rule_fires_on_a_large_day_move() {
    let f = growth().await;
    // Ten units rose from 55 to 60: 50 of 550.
    rule(
        &f,
        json!({ "kind": "daily_move", "instrument_id": f.stock, "threshold": "5" }),
    )
    .await;

    let fired = run(&f).await;

    assert_eq!(fired.len(), 1, "{fired:?}");
    assert_eq!(fired[0]["kind"], json!("daily_move"));
    near(&fired[0]["value"], "9.0909", "0.0001");
}

#[tokio::test]
async fn a_daily_move_rule_measures_the_units_held_through_the_day() {
    let f = growth().await;
    // Ten more units bought today must not dilute the day's move of the ten held.
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        book_steps::deposit(f.account, "2026-11-25", "1000"),
    )
    .await;
    book_steps::record(
        &f.app,
        &f.cookie,
        &f.portfolio,
        json!({
            "account_id": f.account, "instrument_id": f.stock, "kind": "buy",
            "date": "2026-11-25", "quantity": "10", "price": "60",
        }),
    )
    .await;
    rule(
        &f,
        json!({ "kind": "daily_move", "instrument_id": f.stock, "threshold": "5" }),
    )
    .await;

    let fired = run(&f).await;

    assert_eq!(fired.len(), 1, "{fired:?}");
    near(&fired[0]["value"], "9.0909", "0.0001");
}

#[tokio::test]
async fn a_daily_move_rule_stays_quiet_under_its_threshold() {
    let f = growth().await;
    rule(
        &f,
        json!({ "kind": "daily_move", "instrument_id": f.stock, "threshold": "20" }),
    )
    .await;

    assert_eq!(run(&f).await, Vec::<Value>::new());
}

#[tokio::test]
async fn a_drawdown_rule_fires_after_a_fall_from_the_peak() {
    let f = fall().await;
    rule(&f, json!({ "kind": "drawdown", "threshold": "25" })).await;

    let fired = run(&f).await;

    assert_eq!(fired.len(), 1, "{fired:?}");
    assert_eq!(fired[0]["kind"], json!("drawdown"));
    assert_eq!(fired[0]["instrument_name"], Value::Null);
    assert_eq!(fired[0]["instrument_currency"], Value::Null);
    near(&fired[0]["value"], "40", "0.0001");
}

#[tokio::test]
async fn a_drift_rule_fires_for_an_asset_class_past_its_target() {
    let f = fall().await;
    let targets = f
        .app
        .call(Method::PUT, &path(&f, "/targets"))
        .cookie(&f.cookie)
        .json(json!({ "asset_class": { "equity": "50" } }))
        .send()
        .await;
    assert_eq!(targets.status, StatusCode::OK, "{:?}", targets.json());
    rule(&f, json!({ "kind": "drift", "threshold": "30" })).await;

    let fired = run(&f).await;

    assert_eq!(fired.len(), 1, "{fired:?}");
    assert_eq!(fired[0]["kind"], json!("drift"));
    assert_eq!(fired[0]["detail"], json!("equity"));
    near(&fired[0]["value"], "50", "0.0001");
}

#[tokio::test]
async fn a_concentration_rule_fires_for_a_dominant_holding() {
    let f = fall().await;
    rule(&f, json!({ "kind": "concentration", "threshold": "50" })).await;

    let fired = run(&f).await;

    assert_eq!(fired.len(), 1, "{fired:?}");
    assert_eq!(fired[0]["kind"], json!("concentration"));
    assert_eq!(fired[0]["instrument_id"], json!(f.stock));
    near(&fired[0]["value"], "100", "0.0001");
}

#[tokio::test]
async fn a_stale_price_rule_fires_for_an_old_price() {
    let f = fixture(&[("2026-11-10", "50")]).await;
    rule(&f, json!({ "kind": "stale_price" })).await;

    let fired = run(&f).await;

    assert_eq!(fired.len(), 1, "{fired:?}");
    assert_eq!(fired[0]["kind"], json!("stale_price"));
    assert_eq!(fired[0]["detail"], json!("2026-11-10"));
    assert_eq!(fired[0]["threshold"], Value::Null);
    // 2026-11-10 to 2026-11-25 is eleven business days.
    assert_eq!(fired[0]["value"], json!("11"));
}

#[tokio::test]
async fn a_stale_alert_fires_again_for_a_new_price_date() {
    let f = fixture(&[("2026-11-10", "50")]).await;
    rule(&f, json!({ "kind": "stale_price" })).await;
    assert_eq!(run(&f).await.len(), 1);

    // Still stale, but the stored price has moved to another day, and the price
    // date is part of the cooldown key.
    add_prices(&f.app, f.stock, "EUR", &[("2026-11-17", "55")]).await;

    let fired = run(&f).await;
    assert_eq!(fired.len(), 1, "{fired:?}");
    assert_eq!(fired[0]["detail"], json!("2026-11-17"));
}

#[tokio::test]
async fn an_alert_does_not_fire_twice_within_its_cooldown() {
    let f = growth().await;
    rule(
        &f,
        json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50" }),
    )
    .await;

    assert_eq!(run(&f).await.len(), 1);
    assert_eq!(run(&f).await.len(), 0, "the cooldown holds it quiet");
    assert_eq!(inbox(&f).await.len(), 1);

    // Eleven hours on, the breach is still old news.
    f.app.advance(SignedDuration::from_secs(11 * 60 * 60));
    assert_eq!(run(&f).await.len(), 0);
    f.app.advance(SignedDuration::from_secs(11 * 60 * 60));
    assert_eq!(run(&f).await.len(), 0);
    // Past a day it is news again. The steps stay under the session's idle limit.
    f.app.advance(SignedDuration::from_secs(3 * 60 * 60 + 1));
    assert_eq!(run(&f).await.len(), 1);
    assert_eq!(inbox(&f).await.len(), 2);
}

#[tokio::test]
async fn a_portfolio_rule_does_not_fire_twice_within_its_cooldown() {
    let f = fall().await;
    rule(&f, json!({ "kind": "drawdown", "threshold": "25" })).await;

    assert_eq!(run(&f).await.len(), 1);
    // A portfolio rule holds no instrument and no detail; the cooldown's null
    // branches must keep it quiet just the same.
    assert_eq!(run(&f).await, Vec::<Value>::new());
}

#[tokio::test]
async fn a_disabled_rule_does_not_fire() {
    let f = growth().await;
    let stored = rule(
        &f,
        json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50" }),
    )
    .await;
    let updated = f
        .app
        .call(
            Method::PATCH,
            &path(&f, &format!("/alerts/rules/{}", stored["id"])),
        )
        .cookie(&f.cookie)
        .json(json!({ "enabled": false }))
        .send()
        .await;
    assert_eq!(updated.status, StatusCode::OK, "{:?}", updated.json());
    assert_eq!(updated.json()["enabled"], json!(false));

    assert_eq!(run(&f).await, Vec::<Value>::new());
}

#[tokio::test]
async fn deleting_a_rule_removes_its_alerts() {
    let f = growth().await;
    let stored = rule(
        &f,
        json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50" }),
    )
    .await;
    assert_eq!(run(&f).await.len(), 1);

    let deleted = f
        .app
        .call(
            Method::DELETE,
            &path(&f, &format!("/alerts/rules/{}", stored["id"])),
        )
        .cookie(&f.cookie)
        .send()
        .await;

    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    assert_eq!(inbox(&f).await, Vec::<Value>::new());
}
