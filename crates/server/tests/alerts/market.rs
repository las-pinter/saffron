//! The market signals: the two rules every portfolio starts with, their
//! defaults, an edited threshold, and the duplicate refusal.

use saffron_db::instruments::{self, NewInstrument, NewListing};

use crate::support::*;

/// A portfolio whose benchmark is its stored stock.
async fn with_benchmark(closes: &[(&str, &str)]) -> Fixture {
    let f = fixture(closes).await;
    let reply = f
        .app
        .call(Method::PUT, &path(&f, "/benchmark"))
        .cookie(&f.cookie)
        .json(json!({ "instrument_id": f.stock }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    f
}

/// The portfolio's market-signal rules, by kind.
async fn market_rules(f: &Fixture) -> Vec<Value> {
    let reply = f
        .app
        .get(&path(f, "/alerts/rules"))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply
        .json()
        .as_array()
        .expect("a list")
        .iter()
        .filter(|rule| {
            rule["kind"]
                .as_str()
                .is_some_and(|kind| kind.starts_with("market_"))
        })
        .cloned()
        .collect()
}

/// The market alerts a run stored.
async fn market_alerts(f: &Fixture) -> Vec<Value> {
    run(f)
        .await
        .into_iter()
        .filter(|alert| {
            alert["kind"]
                .as_str()
                .is_some_and(|kind| kind.starts_with("market_"))
        })
        .collect()
}

/// The instrument the volatility index is listed as.
async fn vix(app: &crate::common::TestApp) -> i64 {
    let now = "2026-11-25T12:00:00Z".parse().expect("timestamp");
    instruments::create(
        &app.state.pool,
        NewInstrument {
            kind: InstrumentKind::Other,
            name: "CBOE Volatility Index",
            isin: None,
            currency: "USD",
        },
        NewListing {
            provider: "yahoo",
            symbol: "^VIX",
            exchange: None,
            currency: "USD",
            timezone: None,
        },
        now,
    )
    .await
    .expect("the index is stored")
}

#[tokio::test]
async fn a_new_portfolio_watches_both_market_signals() {
    let f = fixture(&[("2026-11-24", "55"), ("2026-11-25", "60")]).await;

    let rules = market_rules(&f).await;

    assert_eq!(rules.len(), 2, "{rules:?}");
    let fall = rules
        .iter()
        .find(|rule| rule["kind"] == json!("market_fall"))
        .expect("the fall rule");
    assert_eq!(fall["threshold"], json!("7"));
    assert_eq!(fall["enabled"], json!(true));
    assert_eq!(fall["grade"], json!("act"));
    let vix = rules
        .iter()
        .find(|rule| rule["kind"] == json!("market_vix"))
        .expect("the index rule");
    assert_eq!(vix["threshold"], json!("30"));
}

#[tokio::test]
async fn a_benchmark_fall_past_the_threshold_fires() {
    // The sixth newest close is the start: from 60 to 45.8 is 23.67%, over the
    // default 7. A five-close window would start at 50 and read 8.4%.
    let f = with_benchmark(&[
        ("2026-11-13", "40"),
        ("2026-11-16", "60"),
        ("2026-11-17", "50"),
        ("2026-11-18", "50"),
        ("2026-11-19", "50"),
        ("2026-11-20", "50"),
        ("2026-11-23", "45.8"),
    ])
    .await;

    let alerts = market_alerts(&f).await;

    assert_eq!(alerts.len(), 1, "{alerts:?}");
    assert_eq!(alerts[0]["kind"], json!("market_fall"));
    assert_eq!(alerts[0]["instrument_id"], json!(f.stock));
    assert_eq!(alerts[0]["threshold"], json!("7"));
    near(&alerts[0]["value"], "23.67", "0.0001");
}

#[tokio::test]
async fn a_fall_over_fewer_than_five_days_raises_nothing() {
    // Two closes 100 to 90 are one day apart: the five-day window has not been
    // measured, so the rule stays silent rather than calling it a five-day fall.
    let f = with_benchmark(&[("2026-11-20", "100"), ("2026-11-23", "90")]).await;

    assert_eq!(market_alerts(&f).await, Vec::<Value>::new());
}

#[tokio::test]
async fn a_fall_of_exactly_the_threshold_fires() {
    // Six closes 50, 50, 50, 50, 50 then 46.5 is exactly 7% over five days.
    let f = with_benchmark(&[
        ("2026-11-16", "50"),
        ("2026-11-17", "50"),
        ("2026-11-18", "50"),
        ("2026-11-19", "50"),
        ("2026-11-20", "50"),
        ("2026-11-23", "46.5"),
    ])
    .await;

    let alerts = market_alerts(&f).await;

    assert_eq!(alerts.len(), 1, "{alerts:?}");
    near(&alerts[0]["value"], "7", "0.0001");
    assert_eq!(alerts[0]["threshold"], json!("7"));
}

#[tokio::test]
async fn a_benchmark_fall_under_the_threshold_stays_quiet() {
    // From 50 to 47.5 is a fall of 5%, under the default 7.
    let f = with_benchmark(&[
        ("2026-11-16", "50"),
        ("2026-11-17", "50"),
        ("2026-11-18", "50"),
        ("2026-11-19", "50"),
        ("2026-11-20", "50"),
        ("2026-11-23", "47.5"),
    ])
    .await;

    assert_eq!(market_alerts(&f).await, Vec::<Value>::new());
}

#[tokio::test]
async fn a_benchmark_with_fewer_than_six_closes_stays_quiet() {
    // One close is not a five-day window, so nothing answers.
    let f = with_benchmark(&[("2026-11-24", "55")]).await;

    assert_eq!(market_alerts(&f).await, Vec::<Value>::new());
}

#[tokio::test]
async fn the_volatility_index_above_thirty_fires() {
    let f = fixture(&[("2026-11-24", "55"), ("2026-11-25", "60")]).await;
    let index = vix(&f.app).await;
    add_prices(&f.app, index, "USD", &[("2026-11-24", "35")]).await;

    let alerts = market_alerts(&f).await;

    assert_eq!(alerts.len(), 1, "{alerts:?}");
    assert_eq!(alerts[0]["kind"], json!("market_vix"));
    assert_eq!(alerts[0]["instrument_id"], json!(index));
    assert_eq!(alerts[0]["value"], json!("35"));
    assert_eq!(alerts[0]["threshold"], json!("30"));
}

#[tokio::test]
async fn a_raised_index_threshold_keeps_the_index_quiet() {
    let f = fixture(&[("2026-11-24", "55"), ("2026-11-25", "60")]).await;
    let index = vix(&f.app).await;
    add_prices(&f.app, index, "USD", &[("2026-11-24", "35")]).await;
    let rule = market_rules(&f)
        .await
        .into_iter()
        .find(|rule| rule["kind"] == json!("market_vix"))
        .expect("the index rule");
    let reply = f
        .app
        .call(
            Method::PATCH,
            &path(&f, &format!("/alerts/rules/{}", rule["id"])),
        )
        .cookie(&f.cookie)
        .json(json!({ "threshold": "40" }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());

    assert_eq!(market_alerts(&f).await, Vec::<Value>::new());
}

#[tokio::test]
async fn an_installation_with_no_index_close_raises_nothing() {
    // No stored ^VIX and no provider answer for it: the signal is silent, not
    // an error.
    let f = fixture(&[("2026-11-24", "55"), ("2026-11-25", "60")]).await;

    assert_eq!(market_alerts(&f).await, Vec::<Value>::new());
}

#[tokio::test]
async fn a_raised_threshold_keeps_the_fall_quiet() {
    let f = with_benchmark(&[
        ("2026-11-16", "50"),
        ("2026-11-17", "50"),
        ("2026-11-18", "50"),
        ("2026-11-19", "50"),
        ("2026-11-20", "50"),
        ("2026-11-23", "45.8"),
    ])
    .await;
    let fall = market_rules(&f)
        .await
        .into_iter()
        .find(|rule| rule["kind"] == json!("market_fall"))
        .expect("the fall rule");
    let reply = f
        .app
        .call(
            Method::PATCH,
            &path(&f, &format!("/alerts/rules/{}", fall["id"])),
        )
        .cookie(&f.cookie)
        .json(json!({ "threshold": "50" }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(reply.json()["threshold"], json!("50"));

    assert_eq!(market_alerts(&f).await, Vec::<Value>::new());
}

#[tokio::test]
async fn a_second_rule_for_one_signal_is_refused() {
    let f = fixture(&[("2026-11-24", "55"), ("2026-11-25", "60")]).await;

    let reply = f
        .app
        .post(&path(&f, "/alerts/rules"))
        .cookie(&f.cookie)
        .json(json!({ "kind": "market_fall", "threshold": "5" }))
        .send()
        .await;

    assert_eq!(reply.status, StatusCode::CONFLICT, "{:?}", reply.json());
    assert_eq!(reply.json()["error"], json!("rule_exists"));
}

#[tokio::test]
async fn the_default_benchmark_answers_when_none_was_chosen() {
    // No benchmark is chosen, so the default fund answers: its stored closes
    // are what the five-day fall is measured on.
    let f = fixture(&[]).await;
    let now = "2026-11-25T12:00:00Z".parse().expect("timestamp");
    let default = instruments::create(
        &f.app.state.pool,
        NewInstrument {
            kind: InstrumentKind::Etf,
            name: "Default benchmark",
            isin: Some("IE00B4L5Y983"),
            currency: "USD",
        },
        NewListing {
            provider: "yahoo",
            symbol: "IWDA.AS",
            exchange: None,
            currency: "USD",
            timezone: None,
        },
        now,
    )
    .await
    .expect("the default benchmark is stored");
    add_prices(
        &f.app,
        default,
        "USD",
        &[
            ("2026-11-16", "50"),
            ("2026-11-17", "50"),
            ("2026-11-18", "50"),
            ("2026-11-19", "50"),
            ("2026-11-20", "50"),
            ("2026-11-23", "45.8"),
        ],
    )
    .await;

    let alerts = market_alerts(&f).await;

    assert_eq!(alerts.len(), 1, "{alerts:?}");
    assert_eq!(alerts[0]["kind"], json!("market_fall"));
    assert_eq!(alerts[0]["instrument_id"], json!(default));
}

#[tokio::test]
async fn the_index_is_read_from_the_provider_when_no_instrument_stores_it() {
    let market = crate::common::instrument_steps::market().await;
    let portfolio = portfolio(&market.app, &market.admin, "Leader").await;

    let reply = market
        .app
        .post(&format!("/api/portfolios/{portfolio}/alerts/run"))
        .cookie(&market.admin)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let alerts: Vec<Value> = reply
        .json()
        .as_array()
        .expect("a list")
        .iter()
        .filter(|alert| alert["kind"] == json!("market_vix"))
        .cloned()
        .collect();

    assert_eq!(alerts.len(), 1, "{alerts:?}");
    assert_eq!(alerts[0]["value"], json!("35"));
    assert_eq!(alerts[0]["detail"], json!("^VIX"));
    assert_eq!(alerts[0]["instrument_id"], Value::Null);
}

#[tokio::test]
async fn a_deleted_signal_rule_comes_back_with_the_threshold_chosen() {
    let f = with_benchmark(&[
        ("2026-11-13", "40"),
        ("2026-11-16", "60"),
        ("2026-11-17", "50"),
        ("2026-11-18", "50"),
        ("2026-11-19", "50"),
        ("2026-11-20", "50"),
        ("2026-11-23", "45.8"),
    ])
    .await;
    let fall = market_rules(&f)
        .await
        .into_iter()
        .find(|rule| rule["kind"] == json!("market_fall"))
        .expect("the fall rule");
    let removed = f
        .app
        .call(
            Method::DELETE,
            &path(&f, &format!("/alerts/rules/{}", fall["id"])),
        )
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT);

    let added = f
        .app
        .post(&path(&f, "/alerts/rules"))
        .cookie(&f.cookie)
        .json(json!({ "kind": "market_fall", "threshold": "9" }))
        .send()
        .await;
    assert_eq!(added.status, StatusCode::CREATED, "{:?}", added.json());
    assert_eq!(added.json()["threshold"], json!("9"));

    // The 23.67% fall passes the re-added rule's 9%, so the alert that fires
    // carries the new threshold.
    let alerts = market_alerts(&f).await;
    assert_eq!(alerts.len(), 1, "{alerts:?}");
    assert_eq!(alerts[0]["threshold"], json!("9"));
}

#[tokio::test]
async fn a_second_pass_asks_the_provider_for_the_index_once_a_day() {
    let market = crate::common::instrument_steps::market().await;
    let portfolio = portfolio(&market.app, &market.admin, "Leader").await;
    let run = || async {
        let reply = market
            .app
            .post(&format!("/api/portfolios/{portfolio}/alerts/run"))
            .cookie(&market.admin)
            .send()
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    };
    run().await;
    let asked = market.yahoo.requests();

    run().await;

    assert_eq!(
        market.yahoo.requests(),
        asked,
        "the day's index close is shared, so a second pass asks nothing"
    );
}

#[tokio::test]
async fn todays_close_is_not_the_end_of_the_reading() {
    // The older closes end 2% down; today's 40 would read as a fall, but the
    // pass measures close to close, so it is ignored.
    let f = with_benchmark(&[
        ("2026-11-16", "50"),
        ("2026-11-17", "50"),
        ("2026-11-18", "50"),
        ("2026-11-19", "50"),
        ("2026-11-20", "50"),
        ("2026-11-23", "49"),
        ("2026-11-25", "40"),
    ])
    .await;

    assert_eq!(market_alerts(&f).await, Vec::<Value>::new());
}

#[tokio::test]
async fn a_stale_stored_index_gives_way_to_the_provider() {
    let market = crate::common::instrument_steps::market().await;
    let portfolio = portfolio(&market.app, &market.admin, "Leader").await;
    // A stored ^VIX whose refresh stopped years ago must not shadow the
    // provider's fresh series.
    let index = vix(&market.app).await;
    add_prices(&market.app, index, "USD", &[("2020-01-02", "20")]).await;

    let reply = market
        .app
        .post(&format!("/api/portfolios/{portfolio}/alerts/run"))
        .cookie(&market.admin)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let alerts: Vec<Value> = reply
        .json()
        .as_array()
        .expect("a list")
        .iter()
        .filter(|alert| alert["kind"] == json!("market_vix"))
        .cloned()
        .collect();

    assert_eq!(alerts.len(), 1, "{alerts:?}");
    assert_eq!(alerts[0]["value"], json!("35"));
    assert_eq!(alerts[0]["detail"], json!("^VIX"));
}

#[tokio::test]
async fn the_provider_is_asked_once_for_two_portfolios() {
    let market = crate::common::instrument_steps::market().await;
    let first = portfolio_id(&market.app, &market.admin, "First").await;
    let second = portfolio_id(&market.app, &market.admin, "Second").await;
    let run = |portfolio: &str| {
        let app = market.app.clone();
        let cookie = market.admin.clone();
        let path = format!("/api/portfolios/{portfolio}/alerts/run");
        async move {
            let reply = app.post(&path).cookie(&cookie).send().await;
            assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        }
    };
    run(&first).await;
    let asked = market.yahoo.requests();

    run(&second).await;

    assert_eq!(
        market.yahoo.requests(),
        asked,
        "the day's index close is shared by the portfolios"
    );
}

/// The id of a portfolio the API just created.
async fn portfolio_id(app: &crate::common::TestApp, cookie: &str, name: &str) -> String {
    let reply = app
        .post("/api/portfolios")
        .cookie(cookie)
        .json(json!({ "name": name }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()["id"]
        .as_i64()
        .expect("the portfolio id")
        .to_string()
}

#[tokio::test]
async fn the_index_must_close_strictly_above_the_threshold() {
    let f = fixture(&[("2026-11-24", "55")]).await;
    let index = vix(&f.app).await;
    add_prices(&f.app, index, "USD", &[("2026-11-24", "30")]).await;

    assert_eq!(market_alerts(&f).await, Vec::<Value>::new());
}

#[tokio::test]
async fn a_stale_benchmark_series_raises_nothing() {
    // The newest close is three weeks old, so the same old fall must not fire.
    let f = with_benchmark(&[
        ("2026-10-26", "60"),
        ("2026-10-27", "50"),
        ("2026-10-28", "50"),
        ("2026-10-29", "50"),
        ("2026-10-30", "50"),
        ("2026-11-02", "45.8"),
    ])
    .await;

    assert_eq!(market_alerts(&f).await, Vec::<Value>::new());
}

#[tokio::test]
async fn todays_index_bar_is_not_a_close() {
    let market = crate::common::instrument_steps::market().await;
    let portfolio = portfolio(&market.app, &market.admin, "Leader").await;
    let index = vix(&market.app).await;
    // Today's stored bar reads 50, but a close is a finished day: the provider's
    // newest finished close is 35.
    add_prices(&market.app, index, "USD", &[("2026-11-25", "50")]).await;

    let reply = market
        .app
        .post(&format!("/api/portfolios/{portfolio}/alerts/run"))
        .cookie(&market.admin)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let alerts: Vec<Value> = reply
        .json()
        .as_array()
        .expect("a list")
        .iter()
        .filter(|alert| alert["kind"] == json!("market_vix"))
        .cloned()
        .collect();

    assert_eq!(alerts.len(), 1, "{alerts:?}");
    assert_eq!(alerts[0]["value"], json!("35"));
}
