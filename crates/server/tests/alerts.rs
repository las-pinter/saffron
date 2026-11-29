//! Alert rules over HTTP: one rule of each kind, the cooldown, the daily pass, and
//! who may read or change rules.

mod common;

use std::str::FromStr;

use axum::http::{Method, StatusCode};
use common::{
    TestApp, book_steps,
    market_steps::add_prices,
    portfolio_steps::{household, portfolio, share},
};
use jiff::SignedDuration;
use rust_decimal::Decimal;
use saffron_core::instrument::InstrumentKind;
use serde_json::{Value, json};

struct Fixture {
    app: TestApp,
    cookie: String,
    portfolio: Value,
    account: i64,
    stock: i64,
}

/// A portfolio with 500 euro spent on ten shares: the price of the 24th and the
/// 25th decide everything else.
async fn fixture(closes: &[(&str, &str)]) -> Fixture {
    let app = TestApp::new().await;
    let cookie = app.setup_admin().await;
    let portfolio = portfolio(&app, &cookie, "Home").await;
    let account = book_steps::account(
        &app,
        &cookie,
        &portfolio,
        json!({ "name": "Book", "kind": "book_entry", "currency": "EUR" }),
    )
    .await;
    let stock = book_steps::instrument(&app, "Nokia", InstrumentKind::Stock, "EUR").await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        book_steps::deposit(account, "2026-11-24", "500"),
    )
    .await;
    book_steps::record(
        &app,
        &cookie,
        &portfolio,
        json!({
            "account_id": account, "instrument_id": stock, "kind": "buy",
            "date": "2026-11-24", "quantity": "10", "price": "50",
        }),
    )
    .await;
    add_prices(&app, stock, "EUR", closes).await;
    Fixture {
        app,
        cookie,
        portfolio,
        account,
        stock,
    }
}

/// Ten shares that held 1000 euro on the 24th and 600 on the 25th.
async fn fall() -> Fixture {
    fixture(&[("2026-11-24", "100"), ("2026-11-25", "60")]).await
}

/// Ten shares that rose from 55 to 60, with 500 euro of cash beside them.
async fn growth() -> Fixture {
    fixture(&[("2026-11-24", "55"), ("2026-11-25", "60")]).await
}

fn path(f: &Fixture, tail: &str) -> String {
    format!("/api/portfolios/{}{tail}", f.portfolio)
}

async fn create(f: &Fixture, body: Value) -> common::Reply {
    f.app
        .post(&path(f, "/alerts/rules"))
        .cookie(&f.cookie)
        .json(body)
        .send()
        .await
}

/// Creates a rule and returns its view.
async fn rule(f: &Fixture, body: Value) -> Value {
    let reply = create(f, body).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()
}

async fn run(f: &Fixture) -> Vec<Value> {
    let reply = f
        .app
        .post(&path(f, "/alerts/run"))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json().as_array().expect("alerts are a list").clone()
}

async fn inbox(f: &Fixture) -> Vec<Value> {
    let reply = f
        .app
        .get(&path(f, "/alerts"))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json().as_array().expect("alerts are a list").clone()
}

fn dec(value: &Value) -> Decimal {
    Decimal::from_str(value.as_str().expect("decimal text")).expect("a decimal")
}

fn near(value: &Value, expected: &str, within: &str) {
    let expected = Decimal::from_str(expected).expect("decimal");
    let within = Decimal::from_str(within).expect("decimal");
    let difference = (dec(value) - expected).abs();
    assert!(
        difference <= within,
        "{value} is not within {within} of {expected}"
    );
}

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

#[tokio::test]
async fn rule_requests_are_validated() {
    let f = growth().await;
    let bad = [
        (
            json!({ "kind": "price_above", "threshold": "10" }),
            "instrument_required",
        ),
        (
            json!({ "kind": "drawdown", "threshold": "10", "instrument_id": f.stock }),
            "instrument_not_allowed",
        ),
        (
            json!({ "kind": "price_above", "instrument_id": 9999, "threshold": "10" }),
            "unknown_instrument",
        ),
        (json!({ "kind": "drawdown" }), "threshold_required"),
        (
            json!({ "kind": "drawdown", "threshold": "0" }),
            "invalid_threshold",
        ),
        (
            json!({ "kind": "drawdown", "threshold": "far" }),
            "invalid_threshold",
        ),
        (
            json!({ "kind": "stale_price", "threshold": "3" }),
            "threshold_not_allowed",
        ),
    ];
    for (body, code) in bad {
        let reply = create(&f, body.clone()).await;
        assert_eq!(
            reply.status,
            StatusCode::BAD_REQUEST,
            "{body}: {:?}",
            reply.json()
        );
        assert_eq!(reply.json()["error"], json!(code), "{body}");
    }
}

#[tokio::test]
async fn a_viewer_reads_rules_but_may_not_write_them() {
    let h = household().await;
    let portfolio = portfolio(&h.app, &h.admin, "Home").await;
    let shared = share(&h.app, &h.admin, &portfolio, "member", "viewer").await;
    assert!(shared.status.is_success(), "{:?}", shared.json());
    let path = format!("/api/portfolios/{portfolio}/alerts/rules");

    let read = h.app.get(&path).cookie(&h.member).send().await;
    assert_eq!(read.status, StatusCode::OK, "{:?}", read.json());

    let write = h
        .app
        .post(&path)
        .cookie(&h.member)
        .json(json!({ "kind": "drawdown", "threshold": "10" }))
        .send()
        .await;
    assert_eq!(write.status, StatusCode::FORBIDDEN, "{:?}", write.json());
}

#[tokio::test]
async fn an_editor_may_create_change_and_delete_rules() {
    let h = household().await;
    let portfolio = portfolio(&h.app, &h.admin, "Home").await;
    share(&h.app, &h.admin, &portfolio, "member", "editor").await;
    let path = format!("/api/portfolios/{portfolio}/alerts/rules");

    let created = h
        .app
        .post(&path)
        .cookie(&h.member)
        .json(json!({ "kind": "drawdown", "threshold": "10" }))
        .send()
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    let id = &created.json()["id"];

    let changed = h
        .app
        .call(Method::PATCH, &format!("{path}/{id}"))
        .cookie(&h.member)
        .json(json!({ "threshold": "12.5" }))
        .send()
        .await;
    assert_eq!(changed.status, StatusCode::OK, "{:?}", changed.json());
    assert_eq!(changed.json()["threshold"], json!("12.5"));
    assert_eq!(changed.json()["enabled"], json!(true));

    let deleted = h
        .app
        .call(Method::DELETE, &format!("{path}/{id}"))
        .cookie(&h.member)
        .send()
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn rules_of_an_unshared_portfolio_are_not_found() {
    let h = household().await;
    let admin_portfolio = portfolio(&h.app, &h.admin, "Home").await;

    let reply = h
        .app
        .get(&format!("/api/portfolios/{admin_portfolio}/alerts/rules"))
        .cookie(&h.member)
        .send()
        .await;

    assert_eq!(reply.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_daily_pass_runs_once_a_day_after_its_hour() {
    let f = growth().await;
    rule(
        &f,
        json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50" }),
    )
    .await;
    let mark = |f: &Fixture| {
        let pool = f.app.state.pool.clone();
        async move {
            saffron_db::settings::get(&pool, saffron_server::alerts::LAST_RUN_KEY)
                .await
                .expect("settings")
        }
    };

    // 12:00 UTC is 14:00 in Helsinki, before the pass.
    assert_eq!(
        saffron_server::alerts::tick(&f.app.state)
            .await
            .expect("the pass"),
        0
    );
    assert_eq!(mark(&f).await, None);

    // 22:00 local: the pass runs and fires the breach.
    f.app.advance(SignedDuration::from_secs(8 * 60 * 60));
    assert_eq!(
        saffron_server::alerts::tick(&f.app.state)
            .await
            .expect("the pass"),
        1
    );
    assert_eq!(mark(&f).await.as_deref(), Some("2026-11-25"));
    let passes: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'alert.pass'")
            .fetch_one(&f.app.state.pool)
            .await
            .expect("audit log");
    assert_eq!(passes, 1, "the pass is audited");

    // The same day never passes twice, even at 23:00: with the alerts cleared, a
    // second pass would fire again, and the mark is what stops it.
    sqlx::query("DELETE FROM alerts")
        .execute(&f.app.state.pool)
        .await
        .expect("clear the inbox");
    f.app.advance(SignedDuration::from_secs(60 * 60));
    assert_eq!(
        saffron_server::alerts::tick(&f.app.state)
            .await
            .expect("the pass"),
        0
    );
    assert_eq!(mark(&f).await.as_deref(), Some("2026-11-25"));

    // The next day has its own pass.
    f.app.advance(SignedDuration::from_secs(24 * 60 * 60));
    assert_eq!(
        saffron_server::alerts::tick(&f.app.state)
            .await
            .expect("the pass"),
        1
    );
    assert_eq!(mark(&f).await.as_deref(), Some("2026-11-26"));
}

#[tokio::test]
async fn an_archived_portfolio_gets_no_daily_pass() {
    let f = growth().await;
    rule(
        &f,
        json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50" }),
    )
    .await;
    let archived = f
        .app
        .post(&path(&f, "/archive"))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(archived.status, StatusCode::OK, "{:?}", archived.json());

    f.app.advance(SignedDuration::from_secs(8 * 60 * 60));

    // 22:00 local, and the pass has no portfolio to visit.
    assert_eq!(
        saffron_server::alerts::tick(&f.app.state)
            .await
            .expect("the pass"),
        0
    );
    assert_eq!(inbox(&f).await, Vec::<Value>::new());
}

#[tokio::test]
async fn a_failing_portfolio_does_not_stop_the_pass() {
    let f = growth().await;
    rule(
        &f,
        json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50" }),
    )
    .await;
    // A second portfolio whose stored book sells units it never held.
    let broken = portfolio(&f.app, &f.cookie, "Broken").await;
    let account = book_steps::account(
        &f.app,
        &f.cookie,
        &broken,
        json!({ "name": "Book", "kind": "book_entry", "currency": "EUR" }),
    )
    .await;
    let stock = book_steps::instrument(&f.app, "Oversold", InstrumentKind::Stock, "EUR").await;
    sqlx::query(
        "INSERT INTO transactions
             (account_id, instrument_id, kind, trade_date, quantity, price, currency,
              created_at, updated_at)
         VALUES (?, ?, 'sell', '2026-11-24', '999', '50', 'EUR',
                 '2026-11-24T00:00:00Z', '2026-11-24T00:00:00Z')",
    )
    .bind(account)
    .bind(stock)
    .execute(&f.app.state.pool)
    .await
    .expect("insert a broken row");
    let created = f
        .app
        .post(&format!(
            "/api/portfolios/{}/alerts/rules",
            broken.as_i64().expect("portfolio id")
        ))
        .cookie(&f.cookie)
        .json(json!({ "kind": "drawdown", "threshold": "10" }))
        .send()
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());

    f.app.advance(SignedDuration::from_secs(8 * 60 * 60));
    let outcome = saffron_server::alerts::tick(&f.app.state).await;

    assert!(outcome.is_err(), "the broken portfolio is reported");
    let mark = saffron_db::settings::get(&f.app.state.pool, saffron_server::alerts::LAST_RUN_KEY)
        .await
        .expect("settings");
    assert_eq!(mark.as_deref(), Some("2026-11-25"), "the day is marked");
    assert_eq!(inbox(&f).await.len(), 1, "the sound portfolio still fired");
}

async fn unread(f: &Fixture) -> i64 {
    let reply = f
        .app
        .get(&path(f, "/alerts/unread"))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()["count"].as_i64().expect("a count")
}

#[tokio::test]
async fn an_alert_can_be_marked_read() {
    let f = growth().await;
    rule(
        &f,
        json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50" }),
    )
    .await;
    let fired = run(&f).await;
    assert_eq!(unread(&f).await, 1);

    let marked = f
        .app
        .post(&path(
            &f,
            &format!("/alerts/{}/read", fired[0]["id"].as_i64().expect("id")),
        ))
        .cookie(&f.cookie)
        .send()
        .await;

    assert_eq!(marked.status, StatusCode::NO_CONTENT);
    assert_eq!(unread(&f).await, 0);
    let listed = inbox(&f).await;
    assert_eq!(listed[0]["read_at"], json!("2026-11-25T12:00:00Z"));
}

#[tokio::test]
async fn marking_all_read_clears_the_count() {
    let f = growth().await;
    rule(
        &f,
        json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50" }),
    )
    .await;
    rule(
        &f,
        json!({ "kind": "price_below", "instrument_id": f.stock, "threshold": "65" }),
    )
    .await;
    assert_eq!(run(&f).await.len(), 2);
    assert_eq!(unread(&f).await, 2);

    let marked = f
        .app
        .post(&path(&f, "/alerts/read"))
        .cookie(&f.cookie)
        .send()
        .await;

    assert_eq!(marked.status, StatusCode::NO_CONTENT);
    assert_eq!(unread(&f).await, 0);
    for alert in inbox(&f).await {
        assert_ne!(alert["read_at"], Value::Null, "{alert}");
    }
}

#[tokio::test]
async fn a_viewer_cannot_mark_alerts_read() {
    let h = household().await;
    let portfolio = portfolio(&h.app, &h.admin, "Home").await;
    share(&h.app, &h.admin, &portfolio, "member", "viewer").await;

    let reply = h
        .app
        .post(&format!("/api/portfolios/{portfolio}/alerts/read"))
        .cookie(&h.member)
        .send()
        .await;

    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{:?}", reply.json());
}

#[tokio::test]
async fn an_unknown_alert_is_not_found() {
    let f = growth().await;

    let reply = f
        .app
        .post(&path(&f, "/alerts/999/read"))
        .cookie(&f.cookie)
        .send()
        .await;

    assert_eq!(reply.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_inbox_lists_the_newest_alerts_first() {
    let f = growth().await;
    rule(
        &f,
        json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50" }),
    )
    .await;
    let first = run(&f).await;
    assert_eq!(first.len(), 1);
    assert_eq!(first[0]["instrument_name"], json!("Nokia"));
    assert_eq!(first[0]["instrument_currency"], json!("EUR"));
    f.app.advance(SignedDuration::from_secs(11 * 60 * 60));
    assert_eq!(run(&f).await, Vec::<Value>::new());
    f.app.advance(SignedDuration::from_secs(11 * 60 * 60));
    assert_eq!(run(&f).await, Vec::<Value>::new());
    f.app.advance(SignedDuration::from_secs(3 * 60 * 60 + 60));
    assert_eq!(run(&f).await.len(), 1);

    let listed = inbox(&f).await;

    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0]["fired_at"], json!("2026-11-26T13:01:00Z"));
    assert_eq!(listed[1]["fired_at"], json!("2026-11-25T12:00:00Z"));
    assert_eq!(listed[0]["instrument_name"], json!("Nokia"));
    assert_eq!(listed[0]["instrument_currency"], json!("EUR"));
}

#[tokio::test]
async fn the_inbox_can_list_only_unread() {
    let f = growth().await;
    rule(
        &f,
        json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50" }),
    )
    .await;
    assert_eq!(run(&f).await.len(), 1);

    let before = f
        .app
        .get(&path(&f, "/alerts?unread=true"))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(before.json().as_array().map(Vec::len), Some(1));

    f.app
        .post(&path(&f, "/alerts/read"))
        .cookie(&f.cookie)
        .send()
        .await;

    let after = f
        .app
        .get(&path(&f, "/alerts?unread=true"))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(after.json(), json!([]));
    let all = f
        .app
        .get(&path(&f, "/alerts?unread=false"))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(all.json().as_array().map(Vec::len), Some(1));
}
