//! Prices over HTTP: the scheduled refresh, the FT fund fallback, the stale flag,
//! manual entry, and the settings that switch the fallback on.

mod common;

use axum::http::{Method, StatusCode};
use common::{
    TestApp,
    instrument_steps::{Market, add, market, member_cookie},
};
use jiff::{SignedDuration, civil::date};
use rust_decimal::Decimal;
use saffron_core::instrument::InstrumentKind;
use saffron_db::{
    instruments::{self, NewInstrument, NewListing},
    prices::{self, Price},
};
use saffron_market::mock::MockMarket;
use saffron_server::refresh;
use serde_json::json;

/// `POST /api/prices/refresh` with the administrator's cookie.
async fn manual_refresh(market: &Market) -> serde_json::Value {
    let reply = market
        .app
        .post("/api/prices/refresh")
        .cookie(&market.admin)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()
}

async fn set_ft_fallback(market: &Market, on: bool) -> (StatusCode, serde_json::Value) {
    let reply = market
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&market.admin)
        .json(json!({ "ft_fallback": on }))
        .send()
        .await;
    (reply.status, reply.json())
}

/// A fund added through the API, with its Yahoo details from the fixtures.
async fn op_fund(market: &Market) -> i64 {
    add(
        market,
        json!({ "symbol": "0P0001DHRJ.F", "isin": "FI4000315700" }),
    )
    .await
    .json()["id"]
        .as_i64()
        .expect("instrument id")
}

/// A fund created from OP's list: it has an OP listing and no Yahoo one.
async fn op_created_fund(market: &Market) -> i64 {
    add(
        market,
        json!({ "provider": "op", "symbol": "FI4000108436" }),
    )
    .await
    .json()["id"]
        .as_i64()
        .expect("instrument id")
}

/// A fund stored directly with one listing, for a case the API fixtures cannot
/// build.
async fn seed_fund(
    market: &Market,
    provider: &str,
    symbol: &str,
    isin: &str,
    currency: &str,
) -> i64 {
    let new = NewInstrument {
        kind: InstrumentKind::Fund,
        name: "A fund",
        isin: Some(isin),
        currency,
    };
    let listing = NewListing {
        provider,
        symbol,
        exchange: None,
        currency,
        timezone: None,
    };
    let now = "2026-11-25T12:00:00Z".parse().expect("timestamp");
    instruments::create(&market.app.state.pool, new, listing, now)
        .await
        .expect("the seeded fund")
}

async fn latest(market: &Market, id: i64) -> serde_json::Value {
    market
        .app
        .get(&format!("/api/instruments/{id}"))
        .cookie(&market.admin)
        .send()
        .await
        .json()["latest_price"]
        .clone()
}

#[tokio::test]
async fn a_manual_refresh_asks_for_every_listing_again() {
    let market = market().await;
    market.app.create_user(&market.admin, "member").await;
    let id = add(&market, json!({ "symbol": "NOKIA.HE" })).await.json()["id"]
        .as_i64()
        .expect("instrument id");

    let first = manual_refresh(&market).await;
    assert!(first["quotes"].as_u64().expect("quotes") >= 1, "{first:?}");
    assert!(
        latest(&market, id).await["close"].is_string(),
        "the first press stores a quote"
    );
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'prices.refresh' AND user_id IS NOT NULL",
    )
    .fetch_one(&market.app.state.pool)
    .await
    .expect("the audit log");
    assert_eq!(audited, 1, "the manual refresh is attributed to its user");

    // The scheduled tick would skip the listing inside QUOTE_INTERVAL; the
    // manual refresh asks anyway.
    let before = market.yahoo.spark_requests();
    let second = manual_refresh(&market).await;
    assert!(
        market.yahoo.spark_requests() > before,
        "{second:?} did not ask the provider again"
    );

    let denied = market
        .app
        .post("/api/prices/refresh")
        .cookie(&member_cookie(&market).await)
        .send()
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN, "{:?}", denied.json());
}

#[tokio::test]
async fn a_failed_history_is_fetched_once_the_provider_returns() {
    let market = market().await;
    let id = add(&market, json!({ "symbol": "NOKIA.HE" })).await.json()["id"].clone();
    // The provider fails: a quote may still arrive, but the history cannot.
    market
        .yahoo
        .fail_yahoo_with(StatusCode::INTERNAL_SERVER_ERROR);
    market.app.advance(SignedDuration::from_hours(48));
    refresh::tick(&market.app.state).await.expect("failed tick");
    assert_eq!(
        prices::history(
            &market.app.state.pool,
            id.as_i64().expect("id"),
            date(2026, 1, 1)
        )
        .await
        .expect("history"),
        Vec::new(),
        "nothing was fetched while the provider failed"
    );

    // An hour later the provider answers again.
    market.app.advance(SignedDuration::from_mins(61));
    market.yahoo.recover();
    refresh::tick(&market.app.state)
        .await
        .expect("recovered tick");

    let fetched = prices::history(
        &market.app.state.pool,
        id.as_i64().expect("id"),
        date(2026, 1, 1),
    )
    .await
    .expect("history");
    assert_eq!(fetched.len(), 1, "the fetched history is not lost");
}

#[tokio::test]
async fn a_failed_quote_waits_out_the_refresh_interval() {
    let market = market().await;
    add(&market, json!({ "symbol": "NOKIA.HE" })).await;
    // Two days on, so the recorded close is older than the refresh interval.
    market.app.advance(SignedDuration::from_hours(48));
    refresh::tick(&market.app.state)
        .await
        .expect("history first");
    // The next tick probes the window before inception, which comes back
    // empty, and marks the listing's history done.
    refresh::tick(&market.app.state)
        .await
        .expect("history marked done");
    market.app.advance(SignedDuration::from_mins(20));
    market
        .yahoo
        .fail_yahoo_with(StatusCode::INTERNAL_SERVER_ERROR);

    let before = market.yahoo.requests();
    let failed_tick = refresh::tick(&market.app.state).await.expect("refresh");
    let after_failed = market.yahoo.requests();
    let next_tick = refresh::tick(&market.app.state).await.expect("refresh");

    assert_eq!(
        (
            failed_tick.failed,
            after_failed - before,
            market.yahoo.requests() - after_failed,
            next_tick.failed
        ),
        (1, 1, 0, 0),
        "one attempt, then nothing until the refresh interval passes"
    );
}

#[tokio::test]
async fn a_fund_quote_waits_for_the_evening_slot() {
    let market = market().await;
    add(&market, json!({ "symbol": "0P0001DHRJ.F" })).await;

    let morning = refresh::tick(&market.app.state).await.expect("refresh");
    market.app.advance(SignedDuration::from_hours(6));
    let evening = refresh::tick(&market.app.state).await.expect("refresh");

    assert_eq!(
        (
            morning.quotes,
            evening.quotes,
            market.yahoo.spark_requests()
        ),
        (0, 0, 1),
        "asked once in the evening, never in the morning, with no close in the fixture"
    );
}

#[tokio::test]
async fn a_fund_with_no_price_is_asked_for_once_an_evening() {
    let market = market().await;
    add(&market, json!({ "symbol": "0P0001DHRJ.F" })).await;
    market.app.advance(SignedDuration::from_hours(6));

    let first = refresh::tick(&market.app.state)
        .await
        .expect("evening tick");
    market.app.advance(SignedDuration::from_mins(30));
    let second = refresh::tick(&market.app.state).await.expect("later tick");

    assert_eq!(
        (first.quotes, second.quotes, market.yahoo.spark_requests()),
        (0, 0, 1),
        "the evening slot is used once, though no price came back"
    );
}

#[tokio::test]
async fn a_new_instrument_gets_history() {
    let mut market = market().await;
    let id = add(&market, json!({ "symbol": "NOKIA.HE" })).await.json()["id"].clone();
    // Saturday: no exchange is open, so only the history backfill can fill this in.
    market.app.advance(SignedDuration::from_hours(72));
    market.admin = market
        .app
        .login("admin", common::ADMIN_PASSWORD)
        .await
        .session_cookie()
        .expect("a fresh session after three days");

    refresh::tick(&market.app.state).await.expect("refresh");
    let history = market
        .app
        .get(&format!(
            "/api/instruments/{}/prices",
            id.as_i64().expect("id")
        ))
        .cookie(&market.admin)
        .send()
        .await
        .json();

    assert_eq!(
        history,
        json!([{ "date": "2026-11-26", "close": "6.639999866485596", "currency": "EUR", "source": "yahoo" }])
    );
}

#[tokio::test]
async fn a_new_instrument_gets_history_and_a_quote_on_a_trading_day() {
    let mut market = market().await;
    let id = add(&market, json!({ "symbol": "NOKIA.HE" })).await.json()["id"].clone();
    market.app.advance(SignedDuration::from_hours(48));
    market.admin = market
        .app
        .login("admin", common::ADMIN_PASSWORD)
        .await
        .session_cookie()
        .expect("a fresh session");

    let done = refresh::tick(&market.app.state).await.expect("refresh");

    assert_eq!(
        (done.history, done.quotes),
        (1, 1),
        "history is fetched even though the same tick also stores a quote"
    );
    assert!(latest(&market, id.as_i64().expect("id")).await["close"].is_string());
}

/// A stock stored with one Yahoo listing, for the deep-history stand-in.
async fn seed_stock(app: &TestApp, symbol: &str) -> i64 {
    let new = NewInstrument {
        kind: InstrumentKind::Stock,
        name: "A deep stock",
        isin: None,
        currency: "EUR",
    };
    let listing = NewListing {
        provider: "yahoo",
        symbol,
        exchange: None,
        currency: "EUR",
        timezone: Some("Europe/Helsinki"),
    };
    let now = "2026-11-25T12:00:00Z".parse().expect("timestamp");
    instruments::create(&app.state.pool, new, listing, now)
        .await
        .expect("the seeded stock")
}

#[tokio::test]
async fn a_new_listing_backfills_twenty_years_in_chunks() {
    let market = market().await;
    let id = seed_stock(&market.app, "DEEP.HE").await;

    refresh::tick(&market.app.state).await.expect("first chunk");
    let first = prices::history(&market.app.state.pool, id, date(1985, 1, 1))
        .await
        .expect("first history");
    assert_eq!(
        first.first().map(|price| price.date),
        Some(date(2016, 11, 25)),
        "the first chunk reaches ten years back"
    );

    refresh::tick(&market.app.state)
        .await
        .expect("second chunk");
    let all = prices::history(&market.app.state.pool, id, date(1985, 1, 1))
        .await
        .expect("all history");
    // The target, 2006-11-25, is a Saturday, so the closest close is Monday's.
    let target = date(2006, 11, 25);
    assert!(
        all.first()
            .is_some_and(|price| price.date >= target && price.date <= date(2006, 11, 29)),
        "twenty years of closes, none older than the target, got {:?}",
        all.first().map(|price| price.date)
    );
    let done: Option<String> = sqlx::query_scalar(
        "SELECT history_done_at FROM instrument_listings WHERE provider = 'yahoo' AND symbol = 'DEEP.HE'",
    )
    .fetch_one(&market.app.state.pool)
    .await
    .expect("history mark");
    assert!(done.is_some(), "the backfill is marked complete");
    assert_eq!(market.yahoo.deep_windows().len(), 2, "one window per chunk");
}

#[tokio::test]
async fn a_backfill_resumes_from_the_oldest_stored_close() {
    let market = market().await;
    seed_stock(&market.app, "DEEP.HE").await;
    refresh::tick(&market.app.state).await.expect("first chunk");
    // A restarted process reads the same pool, so its first tick is this one.
    refresh::tick(&market.app.state)
        .await
        .expect("resumed chunk");

    let windows = market.yahoo.deep_windows();
    assert_eq!(windows.len(), 2, "one request per chunk, none repeated");
    assert_eq!(
        windows[1].1, windows[0].0,
        "the older chunk ends exactly where the newer one starts: {windows:?}"
    );
}

#[tokio::test]
async fn a_weekend_window_start_does_not_end_the_backfill() {
    let market = market().await;
    let id = seed_stock(&market.app, "DEEP.HE").await;
    // Eight days on is 2026-12-03; ten years back is Saturday 2016-12-03,
    // which has no close, so the first close comes after the window's start.
    market.app.advance(SignedDuration::from_hours(8 * 24));

    refresh::tick(&market.app.state).await.expect("first chunk");
    let done: Option<String> = sqlx::query_scalar(
        "SELECT history_done_at FROM instrument_listings WHERE provider = 'yahoo' AND symbol = 'DEEP.HE'",
    )
    .fetch_one(&market.app.state.pool)
    .await
    .expect("history mark");
    assert!(
        done.is_none(),
        "a weekend start is not evidence the provider has nothing older"
    );

    refresh::tick(&market.app.state).await.expect("older chunk");
    let stored = prices::history(&market.app.state.pool, id, date(1985, 1, 1))
        .await
        .expect("history");
    assert!(
        stored
            .first()
            .is_some_and(|price| price.date < date(2016, 12, 5)),
        "the older chunk was fetched, got {:?}",
        stored.first().map(|price| price.date)
    );

    // The frontier sits one day past the target, so the walk ends without a
    // third ten-year chunk.
    refresh::tick(&market.app.state).await.expect("finish");
    let stored = prices::history(&market.app.state.pool, id, date(1985, 1, 1))
        .await
        .expect("history");
    assert!(
        stored
            .first()
            .is_some_and(|price| price.date >= date(2006, 12, 3)),
        "no close older than twenty years, got {:?}",
        stored.first().map(|price| price.date)
    );
    let done: Option<String> = sqlx::query_scalar(
        "SELECT history_done_at FROM instrument_listings WHERE provider = 'yahoo' AND symbol = 'DEEP.HE'",
    )
    .fetch_one(&market.app.state.pool)
    .await
    .expect("history mark");
    assert!(done.is_some(), "the walk ends at the target");
}

#[tokio::test]
async fn a_manual_price_is_not_the_backfill_frontier() {
    let market = market().await;
    let id = seed_stock(&market.app, "DEEP.HE").await;
    refresh::tick(&market.app.state).await.expect("first chunk");
    // An old hand-entered close must not stop the provider's walk.
    let manual = Price {
        instrument_id: id,
        date: date(2010, 1, 4),
        close: "1".parse().expect("decimal"),
        currency: "EUR".to_owned(),
        source: "manual".to_owned(),
        as_of: "2026-11-25T12:00:00Z".parse().expect("timestamp"),
        checked_at: "2026-11-25T12:00:00Z".parse().expect("timestamp"),
    };
    prices::record(&market.app.state.pool, &manual)
        .await
        .expect("the manual price");

    refresh::tick(&market.app.state).await.expect("older chunk");

    let windows = market.yahoo.deep_windows();
    assert_eq!(windows.len(), 2);
    assert_eq!(
        windows[1].1, windows[0].0,
        "the provider's oldest close is the frontier, not the manual 2010 row"
    );
}

#[tokio::test]
async fn a_restarted_process_resumes_the_backfill() {
    let yahoo = MockMarket::start().await;
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join(saffron_db::DATABASE_FILE);
    let first = TestApp::with_database_and_yahoo(&path, &yahoo.url()).await;
    seed_stock(&first, "DEEP.HE").await;
    refresh::tick(&first.state).await.expect("first chunk");

    // A new process opens the same file; its first tick continues the walk.
    let second = TestApp::with_database_and_yahoo(&path, &yahoo.url()).await;
    refresh::tick(&second.state).await.expect("resumed chunk");

    let windows = yahoo.deep_windows();
    assert_eq!(windows.len(), 2, "one request per chunk");
    assert_eq!(
        windows[1].1, windows[0].0,
        "the restarted run continues from the stored close: {windows:?}"
    );
}

#[tokio::test]
async fn a_hand_entered_price_survives_the_backfill() {
    let market = market().await;
    let id = seed_stock(&market.app, "DEEP.HE").await;
    let entered = market
        .app
        .call(
            Method::PUT,
            &format!("/api/instruments/{id}/prices/2020-01-02"),
        )
        .cookie(&market.admin)
        .json(json!({ "close": "7.00" }))
        .send()
        .await;
    assert_eq!(entered.status, StatusCode::OK, "{:?}", entered.json());

    refresh::tick(&market.app.state).await.expect("first chunk");

    let stored = prices::between(
        &market.app.state.pool,
        &[id],
        date(2020, 1, 2),
        date(2020, 1, 2),
    )
    .await
    .expect("the day's price");
    assert_eq!(stored.len(), 1);
    assert_eq!(
        (stored[0].close, stored[0].source.as_str()),
        (Decimal::from(7), "manual"),
        "the provider's 10 did not replace the hand-entered 7"
    );
}

#[tokio::test]
async fn a_quote_older_than_the_fund_rule_sends_the_fund_to_ft() {
    let market = market().await;
    // A fund whose Yahoo price is a year old, stored the way the refresh would.
    let new = saffron_db::instruments::NewInstrument {
        kind: saffron_core::instrument::InstrumentKind::Fund,
        name: "OP-Stale Fund",
        isin: Some("FI4000315700"),
        currency: "EUR",
    };
    let listing = saffron_db::instruments::NewListing {
        provider: "yahoo",
        symbol: "STALE.F",
        exchange: Some("Frankfurt"),
        currency: "EUR",
        timezone: Some("Europe/Berlin"),
    };
    let now = "2026-11-25T12:00:00Z".parse().expect("timestamp");
    let id = saffron_db::instruments::create(&market.app.state.pool, new, listing, now)
        .await
        .expect("create");
    set_ft_fallback(&market, true).await;
    // Yahoo answers, but with a market time from the year before.
    let ancient = "2025-11-25T12:00:00Z".parse().expect("timestamp");
    prices::record(
        &market.app.state.pool,
        &Price {
            instrument_id: id,
            date: date(2025, 11, 25),
            close: "100".parse().expect("decimal"),
            currency: "EUR".to_owned(),
            source: "yahoo".to_owned(),
            as_of: ancient,
            checked_at: ancient,
        },
    )
    .await
    .expect("record");
    market.app.advance(SignedDuration::from_hours(6));

    refresh::tick(&market.app.state).await.expect("refresh");

    assert_eq!(
        latest(&market, id).await["source"].clone(),
        json!("ft"),
        "a stale Yahoo NAV gives way to a fresher FT one"
    );
}

#[tokio::test]
async fn an_old_listing_learns_its_exchange_time_zone() {
    let market = market().await;
    // A listing stored before time zones were saved.
    let listing = saffron_db::instruments::NewListing {
        provider: "yahoo",
        symbol: "NOKIA.HE",
        exchange: Some("HEL"),
        currency: "EUR",
        timezone: None,
    };
    let new = saffron_db::instruments::NewInstrument {
        kind: saffron_core::instrument::InstrumentKind::Stock,
        name: "Nokia",
        isin: None,
        currency: "EUR",
    };
    let now = "2026-11-25T12:00:00Z".parse().expect("timestamp");
    saffron_db::instruments::create(&market.app.state.pool, new, listing, now)
        .await
        .expect("create");

    refresh::tick(&market.app.state).await.expect("refresh");

    let stored = saffron_db::instruments::get(&market.app.state.pool, 1)
        .await
        .expect("get")
        .expect("instrument");
    assert_eq!(
        stored.listings[0].timezone.as_deref(),
        Some("Europe/Helsinki")
    );
}

#[tokio::test]
async fn an_unknown_symbol_is_not_polled_for_its_time_zone_every_tick() {
    let market = market().await;
    // A listing Yahoo has nothing for: its details call answers 404.
    let new = saffron_db::instruments::NewInstrument {
        kind: saffron_core::instrument::InstrumentKind::Stock,
        name: "Ghost",
        isin: None,
        currency: "EUR",
    };
    let listing = saffron_db::instruments::NewListing {
        provider: "yahoo",
        symbol: "NOSUCH123XX",
        exchange: None,
        currency: "EUR",
        timezone: None,
    };
    let now = "2026-11-25T12:00:00Z".parse().expect("timestamp");
    saffron_db::instruments::create(&market.app.state.pool, new, listing, now)
        .await
        .expect("create");

    refresh::tick(&market.app.state).await.expect("first tick");
    let asked = market.yahoo.requests();
    refresh::tick(&market.app.state).await.expect("second tick");

    assert_eq!(market.yahoo.requests() - asked, 0, "the lookup waits a day");
}
#[tokio::test]
async fn no_quote_is_fetched_while_the_exchange_is_closed() {
    let market = market().await;
    let id = add(&market, json!({ "symbol": "NOKIA.HE" })).await.json()["id"].clone();
    let id = id.as_i64().expect("id");
    refresh::tick(&market.app.state).await.expect("refresh");
    let wednesday = prices::latest(&market.app.state.pool, id)
        .await
        .expect("latest")
        .expect("a quote");
    // Saturday at 14:00 Helsinki.
    market.app.advance(SignedDuration::from_hours(72));

    let done = refresh::tick(&market.app.state).await.expect("refresh");

    let saturday = prices::latest(&market.app.state.pool, id)
        .await
        .expect("latest")
        .expect("the same quote");
    assert_eq!(
        (done.quotes, saturday.checked_at, wednesday.checked_at),
        (
            0,
            wednesday.checked_at,
            "2026-11-25T12:00:00Z".parse().expect("timestamp")
        )
    );
}

#[tokio::test]
async fn quotes_come_in_one_request_for_every_listing() {
    let mut market = market().await;
    let nokia = add(&market, json!({ "symbol": "NOKIA.HE" })).await.json()["id"].clone();
    let vodafone = add(&market, json!({ "symbol": "VOD.L" })).await.json()["id"].clone();
    // Two days on, so the recorded closes are older than the refresh interval.
    market.app.advance(SignedDuration::from_hours(48));
    market.admin = market
        .app
        .login("admin", common::ADMIN_PASSWORD)
        .await
        .session_cookie()
        .expect("a fresh session");
    let done = refresh::tick(&market.app.state).await.expect("refresh");

    assert_eq!(
        (done.quotes, market.yahoo.spark_requests()),
        (2, 1),
        "two quotes, one batched request"
    );
    assert_eq!(
        (
            latest(&market, nokia.as_i64().expect("id")).await["close"].clone(),
            latest(&market, vodafone.as_i64().expect("id")).await["close"].clone()
        ),
        (json!("6.639999866485596"), json!("1.0305000305175781")),
        "pence are stored in pounds"
    );
}

#[tokio::test]
async fn when_yahoo_fails_the_ft_fallback_supplies_the_nav() {
    let market = market().await;
    let id = op_fund(&market).await;
    set_ft_fallback(&market, true).await;
    // Funds are due after 20:00 Helsinki; the clock starts at 14:00.
    market.app.advance(SignedDuration::from_hours(6));
    market
        .yahoo
        .fail_yahoo_with(StatusCode::INTERNAL_SERVER_ERROR);

    let done = refresh::tick(&market.app.state).await.expect("refresh");

    assert_eq!(
        (done.quotes, latest(&market, id).await),
        (
            1,
            json!({
                "date": "2026-11-25",
                "close": "136.87",
                "currency": "EUR",
                "source": "ft",
                "as_of": "2026-11-25T00:00:00Z",
                "checked_at": "2026-11-25T18:00:00Z",
                "stale": false,
            })
        )
    );
}

#[tokio::test]
async fn an_ft_price_in_another_currency_is_refused() {
    let market = market().await;
    market.yahoo.serve_two_currency_funds();
    let id = op_fund(&market).await;
    set_ft_fallback(&market, true).await;
    market.app.advance(SignedDuration::from_hours(6));
    market
        .yahoo
        .fail_yahoo_with(StatusCode::INTERNAL_SERVER_ERROR);

    refresh::tick(&market.app.state).await.expect("refresh");

    assert_eq!(
        latest(&market, id).await,
        json!(null),
        "an EUR fund does not take a USD price"
    );
}

#[tokio::test]
async fn an_op_fund_takes_its_nav_from_the_op_list() {
    let market = market().await;
    let id = op_created_fund(&market).await;
    // Funds are due after 20:00 Helsinki; the clock starts at 14:00.
    market.app.advance(SignedDuration::from_hours(6));

    let done = refresh::tick(&market.app.state).await.expect("refresh");

    let latest = latest(&market, id).await;
    assert_eq!(
        (
            done.quotes,
            latest["date"].clone(),
            latest["close"].clone(),
            latest["currency"].clone(),
            latest["source"].clone(),
            latest["as_of"].clone(),
        ),
        (
            1,
            json!("2026-09-30"),
            json!("213.79"),
            json!("EUR"),
            json!("op"),
            json!("2026-09-30T00:00:00Z"),
        )
    );
}

#[tokio::test]
async fn an_op_nav_is_not_stored_again_the_next_evening() {
    let market = market().await;
    op_created_fund(&market).await;
    market.app.advance(SignedDuration::from_hours(6));
    refresh::tick(&market.app.state)
        .await
        .expect("first evening");

    market.app.advance(SignedDuration::from_hours(24));
    let done = refresh::tick(&market.app.state)
        .await
        .expect("next evening");

    assert_eq!(done.quotes, 0, "the same NAV date is not stored again");
}

#[tokio::test]
async fn the_op_switch_skips_the_op_prices() {
    let market = market().await;
    let id = op_created_fund(&market).await;
    let saved = market
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&market.admin)
        .json(json!({ "op_funds": false }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK);
    market.app.advance(SignedDuration::from_hours(6));

    let done = refresh::tick(&market.app.state).await.expect("refresh");

    assert_eq!(
        (done.quotes, latest(&market, id).await),
        (0, json!(null)),
        "OP is not read while the switch is off"
    );
}

#[tokio::test]
async fn an_op_nav_never_replaces_a_manual_price() {
    let market = market().await;
    let id = op_created_fund(&market).await;
    let at = "2026-11-20T10:00:00Z".parse().expect("timestamp");
    prices::record(
        &market.app.state.pool,
        &Price {
            instrument_id: id,
            date: date(2026, 9, 30),
            close: "100".parse().expect("decimal"),
            currency: "EUR".to_owned(),
            source: prices::MANUAL.to_owned(),
            as_of: at,
            checked_at: at,
        },
    )
    .await
    .expect("the manual price");
    market.app.advance(SignedDuration::from_hours(6));

    refresh::tick(&market.app.state).await.expect("refresh");

    let latest = latest(&market, id).await;
    assert_eq!(
        (latest["source"].clone(), latest["close"].clone()),
        (json!("manual"), json!("100"))
    );
}

#[tokio::test]
async fn a_yahoo_listed_fund_on_the_op_list_takes_the_op_nav() {
    let market = market().await;
    let id = seed_fund(&market, "yahoo", "LEGACY", "FI4000108436", "EUR").await;
    // Funds are due after 20:00 Helsinki; the clock starts at 14:00.
    market.app.advance(SignedDuration::from_hours(6));

    let done = refresh::tick(&market.app.state).await.expect("refresh");

    let latest = latest(&market, id).await;
    assert_eq!(
        (
            done.quotes,
            latest["date"].clone(),
            latest["close"].clone(),
            latest["source"].clone(),
        ),
        (1, json!("2026-09-30"), json!("213.79"), json!("op"))
    );
}

#[tokio::test]
async fn an_op_listing_absent_from_the_list_is_not_repriced_every_tick() {
    let market = market().await;
    seed_fund(&market, "op", "FI4000315700", "FI4000315700", "EUR").await;
    market.app.advance(SignedDuration::from_hours(6));

    let first = refresh::tick(&market.app.state).await.expect("the evening");
    market.app.advance(SignedDuration::from_mins(30));
    let later = refresh::tick(&market.app.state).await.expect("later");

    assert_eq!(
        (first.quotes, first.failed, later.failed),
        (0, 1, 0),
        "OP does not list the fund; the attempt waits out the slot"
    );
}

#[tokio::test]
async fn an_op_nav_in_another_currency_is_refused() {
    let market = market().await;
    // A fund Yahoo listed in dollars, whose ISIN OP's list carries.
    let id = seed_fund(&market, "yahoo", "LEGACY", "FI4000108436", "USD").await;
    market.app.advance(SignedDuration::from_hours(6));

    let done = refresh::tick(&market.app.state).await.expect("refresh");

    assert_eq!(
        (done.quotes, latest(&market, id).await),
        (0, json!(null)),
        "an EUR NAV does not price a USD fund"
    );
}

#[tokio::test]
async fn an_op_outage_waits_out_the_evening_slot() {
    let market = market().await;
    seed_fund(&market, "op", "FI4000108436", "FI4000108436", "EUR").await;
    market.yahoo.serve_challenge_page();
    market.app.advance(SignedDuration::from_hours(6));

    let first = refresh::tick(&market.app.state).await.expect("the evening");
    market.app.advance(SignedDuration::from_mins(30));
    let later = refresh::tick(&market.app.state).await.expect("later");

    assert_eq!(
        (first.quotes, first.failed, later.quotes, later.failed),
        (0, 1, 0, 0),
        "one attempt an evening, whatever the list answers"
    );
}
