//! The daily pass: its hour, its mark, the catch-up, and a failing portfolio.

use crate::support::*;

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
async fn a_pass_missed_by_a_down_server_runs_on_the_next_day() {
    let f = growth().await;
    rule(
        &f,
        json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50" }),
    )
    .await;
    // The pass last ran two days ago: the 24th's window went by with the server
    // down.
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES ('alerts.last_run_day', '2026-11-23')
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
    )
    .execute(&f.app.state.pool)
    .await
    .expect("the day mark");
    let mark = |f: &Fixture| {
        let pool = f.app.state.pool.clone();
        async move {
            saffron_db::settings::get(&pool, saffron_server::alerts::LAST_RUN_KEY)
                .await
                .expect("settings")
        }
    };

    // 14:00 local on the 25th: the missed day's pass runs at once.
    assert_eq!(
        saffron_server::alerts::tick(&f.app.state)
            .await
            .expect("the catch-up"),
        1
    );
    assert_eq!(mark(&f).await.as_deref(), Some("2026-11-24"));
    // It runs once, not on every tick that day.
    assert_eq!(
        saffron_server::alerts::tick(&f.app.state)
            .await
            .expect("the second tick"),
        0
    );

    // The day keeps its own pass at its hour, even though the catch-up fired the
    // same alert within the cooldown.
    f.app.advance(SignedDuration::from_secs(8 * 60 * 60));
    saffron_server::alerts::tick(&f.app.state)
        .await
        .expect("the day's pass");
    assert_eq!(mark(&f).await.as_deref(), Some("2026-11-25"));
    let passes: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'alert.pass'")
            .fetch_one(&f.app.state.pool)
            .await
            .expect("audit log");
    assert_eq!(passes, 2, "the catch-up and the day's pass are audited");
}

#[tokio::test]
async fn a_mark_in_the_future_does_not_stop_the_day() {
    let f = growth().await;
    rule(
        &f,
        json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50" }),
    )
    .await;
    // A clock that ran ahead left tomorrow's mark; today's pass must still run
    // and replace it.
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES ('alerts.last_run_day', '2026-11-26')
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
    )
    .execute(&f.app.state.pool)
    .await
    .expect("the future mark");
    f.app.advance(SignedDuration::from_secs(8 * 60 * 60));

    let fired = saffron_server::alerts::tick(&f.app.state)
        .await
        .expect("the pass");

    assert_eq!(fired, 1);
    let mark = saffron_db::settings::get(&f.app.state.pool, saffron_server::alerts::LAST_RUN_KEY)
        .await
        .expect("settings");
    assert_eq!(mark.as_deref(), Some("2026-11-25"));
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
