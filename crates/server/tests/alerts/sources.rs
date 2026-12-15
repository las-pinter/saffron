//! The risk-level source: a figure entering amber or red alerts once at its
//! grade, a held level stays quiet, and a figure that recovers can alert again.

use saffron_core::risk::{Figure, Thresholds};

use crate::support::*;

/// The alerts stored for one figure at one level, with their grades.
async fn risk_alerts(f: &Fixture, detail: &str) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT a.grade FROM alerts a JOIN alert_rules r ON r.id = a.rule_id
         WHERE r.kind = 'risk_level' AND a.detail = ? ORDER BY a.id",
    )
    .bind(detail)
    .fetch_all(&f.app.state.pool)
    .await
    .expect("the risk alerts")
}

/// Sets the portfolio's own lines for the largest-holding figure.
async fn holding_lines(f: &Fixture, amber: i64, red: i64) {
    let portfolio = f.portfolio.as_i64().expect("portfolio id");
    saffron_db::risk::store(
        &f.app.state.pool,
        portfolio,
        &[(
            Figure::LargestHolding,
            Thresholds {
                amber: Decimal::from(amber),
                red: Decimal::from(red),
            },
        )],
    )
    .await
    .expect("the lines");
}

/// Runs the daily pass a local day later; the first call reaches 22:00.
async fn next_pass(f: &Fixture, hours: i64) {
    f.app.advance(SignedDuration::from_hours(hours));
    saffron_server::alerts::tick(&f.app.state)
        .await
        .expect("the pass");
}

#[tokio::test]
async fn a_red_figure_alerts_once_at_watch_and_again_after_it_recovers() {
    // One holding is the whole portfolio, above the 30% red line.
    let f = growth().await;
    set_risk_levels(&f.app, true).await;

    next_pass(&f, 8).await;
    assert_eq!(risk_alerts(&f, "largest_holding:red").await, ["watch"]);

    // Still red a day later, past the cooldown: the held level stays quiet.
    next_pass(&f, 24).await;
    assert_eq!(risk_alerts(&f, "largest_holding:red").await, ["watch"]);

    // Lines above the figure turn it green; lowering them again turns it red.
    holding_lines(&f, 100, 101).await;
    next_pass(&f, 24).await;
    holding_lines(&f, 20, 30).await;
    next_pass(&f, 24).await;
    assert_eq!(
        risk_alerts(&f, "largest_holding:red").await,
        ["watch", "watch"]
    );
}

#[tokio::test]
async fn a_pass_that_cannot_store_its_alert_leaves_the_red_figure_to_the_next() {
    let f = growth().await;
    set_risk_levels(&f.app, true).await;
    let pool = &f.app.state.pool;
    sqlx::query(
        "CREATE TRIGGER refuse_alerts BEFORE INSERT ON alerts
         BEGIN SELECT RAISE(ABORT, 'refused'); END",
    )
    .execute(pool)
    .await
    .expect("the trigger");
    f.app.advance(SignedDuration::from_hours(8));
    // The pass fails or logs the failure; either way no alert is stored.
    let _ = saffron_server::alerts::tick(&f.app.state).await;
    sqlx::query("DROP TRIGGER refuse_alerts")
        .execute(pool)
        .await
        .expect("the trigger dropped");

    next_pass(&f, 24).await;

    assert_eq!(risk_alerts(&f, "largest_holding:red").await, ["watch"]);
}

#[tokio::test]
async fn an_amber_figure_alerts_at_the_lower_grade() {
    let f = growth().await;
    set_risk_levels(&f.app, true).await;
    holding_lines(&f, 50, 101).await;

    next_pass(&f, 8).await;

    assert_eq!(risk_alerts(&f, "largest_holding:amber").await, ["info"]);
    assert_eq!(
        risk_alerts(&f, "largest_holding:red").await,
        Vec::<String>::new()
    );
}

#[tokio::test]
async fn a_new_portfolio_starts_with_the_risk_and_outlook_rules() {
    let f = growth().await;

    let reply = f
        .app
        .get(&path(&f, "/alerts/rules"))
        .cookie(&f.cookie)
        .send()
        .await;

    let rules = reply.json();
    let of = |kind: &str| {
        rules
            .as_array()
            .expect("a list")
            .iter()
            .find(|rule| rule["kind"] == json!(kind))
            .cloned()
            .unwrap_or_else(|| panic!("no {kind} rule"))
    };
    let risk = of("risk_level");
    assert_eq!(risk["threshold"], Value::Null);
    assert_eq!(risk["grade"], json!("watch"));
    assert_eq!(risk["lower_grade"], json!("info"));
    let outlook = of("outlook_fall");
    assert_eq!(outlook["threshold"], json!("50"));
    assert_eq!(outlook["grade"], json!("watch"));

    // One of each per portfolio.
    let second = create(&f, json!({ "kind": "risk_level" })).await;
    assert_eq!(second.status, StatusCode::CONFLICT, "{:?}", second.json());
}
