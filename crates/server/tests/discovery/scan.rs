//! The scan: the metrics it stores, and the fit ranking computed on read.

use axum::http::{Method, StatusCode};
use jiff::SignedDuration;
use saffron_server::discovery;
use serde_json::json;

use crate::{
    common::USER_PASSWORD,
    support::{ALPHA, BETA, Fixture, discover, fixture, instrument, universe},
};

/// The scan runs, and the discover view ranks the candidates by the fit formula.
#[tokio::test]
async fn the_scan_ranks_by_the_fit_formula() {
    let f = fixture().await;
    let alpha = instrument(&f.app, "Alpha ETF", "ALPHA.DE", ALPHA).await;
    let beta = instrument(&f.app, "Beta ETF", "BETA.DE", BETA).await;
    universe(&f, alpha, Some("0")).await;
    universe(&f, beta, None).await;

    discovery::tick(&f.app.state).await.expect("the scan");

    let view = discover(&f, &f.cookie).await;
    let candidates = view["candidates"].as_array().expect("candidates");
    assert_eq!(view["scanned_day"], "2026-11-25");
    assert_eq!(candidates[0]["name"], "Alpha ETF");
    // 30 return + 20 zero fee + 20 zero drawdown + 15 neutral drift.
    assert_eq!(candidates[0]["fit_percent"], "85", "{:?}", candidates[0]);
    assert_eq!(candidates[0]["return_6m"], "10");
    assert_eq!(candidates[0]["drawdown"], "0");
    assert_eq!(candidates[0]["as_of"], "2026-11-24");
    assert_eq!(candidates[0]["checked_at"], "2026-11-25T12:00:00Z");
    assert_eq!(candidates[1]["name"], "Beta ETF");
    // 0 return + 10 unknown fee + 15 drawdown (10 of 40) + 15 neutral drift.
    assert_eq!(candidates[1]["fit_percent"], "40", "{:?}", candidates[1]);
    assert_eq!(candidates[1]["drawdown"], "10");
}

/// A target makes the class's gap close the drift part of the fit.
#[tokio::test]
async fn a_target_lifts_the_equity_candidate() {
    let f = fixture().await;
    let alpha = instrument(&f.app, "Alpha ETF", "ALPHA.DE", ALPHA).await;
    let beta = instrument(&f.app, "Beta ETF", "BETA.DE", BETA).await;
    universe(&f, alpha, Some("0")).await;
    universe(&f, beta, None).await;
    let classified = f
        .app
        .call(
            Method::PUT,
            &format!("/api/instruments/{beta}/classification"),
        )
        .cookie(&f.cookie)
        .json(json!({ "asset_class": "bond", "region": "europe" }))
        .send()
        .await;
    assert_eq!(classified.status, StatusCode::OK, "{:?}", classified.json());
    let targets = f
        .app
        .call(
            Method::PUT,
            &format!("/api/portfolios/{}/targets", f.portfolio),
        )
        .cookie(&f.cookie)
        .json(json!({ "asset_class": { "equity": "70" } }))
        .send()
        .await;
    assert_eq!(targets.status, StatusCode::OK, "{:?}", targets.json());

    discovery::tick(&f.app.state).await.expect("the scan");

    let view = discover(&f, &f.cookie).await;
    let candidates = view["candidates"].as_array().expect("candidates");
    // Alpha closes the whole equity gap: 30 + 20 + 20 + 30.
    assert_eq!(candidates[0]["fit_percent"], "100", "{:?}", candidates[0]);
    // Beta's class has no target, so its drift stays neutral: 0 + 10 + 15 + 15.
    assert_eq!(candidates[1]["fit_percent"], "40", "{:?}", candidates[1]);
    assert_eq!(candidates[0]["asset_class"], "equity");
    assert_eq!(candidates[1]["asset_class"], "bond");
}

/// A candidate without a price history is listed after the scanned ones.
#[tokio::test]
async fn an_unpriced_candidate_is_listed_last_without_a_fit() {
    let f = fixture().await;
    let alpha = instrument(&f.app, "Alpha ETF", "ALPHA.DE", ALPHA).await;
    let likeless = instrument(&f.app, "No Prices", "NONE.DE", &[]).await;
    universe(&f, alpha, Some("0")).await;
    universe(&f, likeless, None).await;

    discovery::tick(&f.app.state).await.expect("the scan");

    let view = discover(&f, &f.cookie).await;
    let candidates = view["candidates"].as_array().expect("candidates");
    assert_eq!(candidates[0]["name"], "Alpha ETF");
    assert_eq!(candidates[1]["name"], "No Prices");
    assert_eq!(candidates[1]["fit_percent"], serde_json::Value::Null);
    assert_eq!(candidates[1]["return_6m"], serde_json::Value::Null);
}

/// A watchlist candidate outside the universe is scanned too.
#[tokio::test]
async fn the_scan_covers_a_watched_instrument() {
    let f = fixture().await;
    let alpha = instrument(&f.app, "Alpha ETF", "ALPHA.DE", ALPHA).await;
    universe(&f, alpha, Some("0")).await;
    let watched = instrument(&f.app, "Watched Fund", "WATCH.F", BETA).await;
    let added = f
        .app
        .post(&format!(
            "/api/portfolios/{}/discover/watchlist",
            f.portfolio
        ))
        .cookie(&f.cookie)
        .json(json!({ "instrument_id": watched }))
        .send()
        .await;
    assert_eq!(added.status, StatusCode::CREATED, "{:?}", added.json());
    let again = f
        .app
        .post(&format!(
            "/api/portfolios/{}/discover/watchlist",
            f.portfolio
        ))
        .cookie(&f.cookie)
        .json(json!({ "instrument_id": watched }))
        .send()
        .await;
    assert_eq!(again.status, StatusCode::OK, "{:?}", again.json());
    let audits: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'discover.watch'")
            .fetch_one(&f.app.state.pool)
            .await
            .expect("the audit log");
    assert_eq!(audits, 1);
    assert_eq!(
        discover(&f, &f.cookie).await["candidates"]
            .as_array()
            .expect("candidates")
            .iter()
            .find(|candidate| candidate["instrument_id"] == watched)
            .expect("the watched candidate")["watched"],
        true
    );

    discovery::tick(&f.app.state).await.expect("the scan");

    let view = discover(&f, &f.cookie).await;
    let candidate = view["candidates"]
        .as_array()
        .expect("candidates")
        .iter()
        .find(|candidate| candidate["instrument_id"] == watched)
        .expect("the watched candidate")
        .clone();
    assert_eq!(candidate["as_of"], "2026-11-24", "{candidate:?}");
    assert_eq!(candidate["return_6m"], "5", "{candidate:?}");

    let removed = f
        .app
        .call(
            Method::DELETE,
            &format!(
                "/api/portfolios/{}/discover/watchlist/{watched}",
                f.portfolio
            ),
        )
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT);
    assert!(
        discover(&f, &f.cookie).await["candidates"]
            .as_array()
            .expect("candidates")
            .iter()
            .all(|candidate| candidate["instrument_id"] != watched)
    );
    let again = f
        .app
        .call(
            Method::DELETE,
            &format!(
                "/api/portfolios/{}/discover/watchlist/{watched}",
                f.portfolio
            ),
        )
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(again.status, StatusCode::NOT_FOUND);
}

/// A viewer may read the discover page but may not change the watchlist.
#[tokio::test]
async fn a_viewer_reads_but_cannot_watch() {
    let household = crate::common::portfolio_steps::household().await;
    let id =
        crate::common::portfolio_steps::portfolio(&household.app, &household.admin, "Home").await;
    let shared = crate::common::portfolio_steps::share(
        &household.app,
        &household.admin,
        &id,
        "member",
        "viewer",
    )
    .await;
    assert_eq!(shared.status, StatusCode::NO_CONTENT, "{:?}", shared.json());
    let portfolio = id.as_i64().expect("portfolio id");
    let f = Fixture {
        app: household.app,
        cookie: household.admin.clone(),
        portfolio,
        seen: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
        replies: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
    };
    let alpha = instrument(&f.app, "Alpha ETF", "ALPHA.DE", ALPHA).await;

    let read = f
        .app
        .get(&format!("/api/portfolios/{portfolio}/discover"))
        .cookie(&household.member)
        .send()
        .await;
    assert_eq!(read.status, StatusCode::OK, "{:?}", read.json());

    let write = f
        .app
        .post(&format!("/api/portfolios/{portfolio}/discover/watchlist"))
        .cookie(&household.member)
        .json(json!({ "instrument_id": alpha }))
        .send()
        .await;
    assert_eq!(write.status, StatusCode::FORBIDDEN, "{:?}", write.json());
}

/// A manual press scans before 08:00 and leaves the daily pass open.
#[tokio::test]
async fn a_manual_scan_runs_before_the_daily_hour() {
    let f = fixture().await;
    let alpha = instrument(&f.app, "Alpha ETF", "ALPHA.DE", ALPHA).await;
    universe(&f, alpha, Some("0")).await;
    // The daily job does nothing before 08:00 local; this press does.
    f.app.advance(-SignedDuration::from_hours(8));

    let reply = f
        .app
        .post("/api/discover/scan")
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(reply.json()["scanned"], 1, "{:?}", reply.json());

    let view = discover(&f, &f.cookie).await;
    assert_eq!(view["scanned_day"], "2026-11-25");
    assert_eq!(view["candidates"][0]["return_6m"], "10");

    // No day is marked, so the 08:00 pass still runs the scan and the review.
    assert_eq!(
        saffron_db::settings::get(&f.app.state.pool, discovery::SCANNED_ON)
            .await
            .expect("clean read"),
        None
    );
}

/// Only an administrator may run the scan on demand.
#[tokio::test]
async fn a_manual_scan_is_for_administrators_only() {
    let f = fixture().await;
    f.app.create_user(&f.cookie, "member").await;
    let member = f
        .app
        .login("member", USER_PASSWORD)
        .await
        .session_cookie()
        .expect("cookie");

    let denied = f
        .app
        .post("/api/discover/scan")
        .cookie(&member)
        .send()
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN, "{:?}", denied.json());
}

/// The scan job runs once per local day.
#[tokio::test]
async fn the_scan_is_marked_for_the_day() {
    let f = fixture().await;
    let alpha = instrument(&f.app, "Alpha ETF", "ALPHA.DE", ALPHA).await;
    universe(&f, alpha, Some("0")).await;

    // Before 08:00 local the job does nothing.
    f.app.advance(-SignedDuration::from_hours(8));
    discovery::tick(&f.app.state).await.expect("the early tick");
    assert_eq!(
        saffron_db::settings::get(&f.app.state.pool, discovery::SCANNED_ON)
            .await
            .expect("clean read"),
        None
    );
    f.app.advance(SignedDuration::from_hours(8));

    discovery::tick(&f.app.state).await.expect("the scan");
    discovery::tick(&f.app.state)
        .await
        .expect("the second tick");

    assert_eq!(
        saffron_db::settings::get(&f.app.state.pool, discovery::SCANNED_ON)
            .await
            .expect("clean read"),
        Some("2026-11-25".to_owned())
    );
    let runs: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'discovery.scan'")
            .fetch_one(&f.app.state.pool)
            .await
            .expect("the audit log");
    assert_eq!(runs, 1);
}

/// A window that loses its second close loses its scan too.
#[tokio::test]
async fn a_window_without_a_second_close_clears_the_scan() {
    let f = fixture().await;
    let alpha = instrument(&f.app, "Alpha ETF", "ALPHA.DE", ALPHA).await;
    universe(&f, alpha, Some("0")).await;
    discovery::tick(&f.app.state).await.expect("the scan");
    assert_eq!(
        discover(&f, &f.cookie).await["candidates"][0]["fit_percent"],
        "85"
    );

    // Leave one close inside the six-month window.
    for (day, _) in ALPHA.iter().skip(1) {
        sqlx::query("DELETE FROM prices WHERE instrument_id = ? AND date = ?")
            .bind(alpha)
            .bind(day)
            .execute(&f.app.state.pool)
            .await
            .expect("delete the price");
    }
    saffron_db::settings::remove(&f.app.state.pool, discovery::SCANNED_ON)
        .await
        .expect("clear the mark");
    discovery::tick(&f.app.state).await.expect("the scan again");

    let view = discover(&f, &f.cookie).await;
    assert_eq!(
        view["candidates"][0]["fit_percent"],
        serde_json::Value::Null
    );
    assert_eq!(view["candidates"][0]["return_6m"], serde_json::Value::Null);
}
