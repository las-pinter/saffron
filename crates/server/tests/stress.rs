//! Stress tests over HTTP: a hand-computed 2008 replay, a holding replaying on
//! its labelled stand-in, one that neither history nor a stand-in can measure,
//! and a custom shock that touches one currency only.

mod common;

use axum::http::{Method, StatusCode};
use common::{
    Reply,
    book_steps::{self, deposit},
    instrument_steps::{Market, market},
    market_steps::{add_fx, add_prices},
    portfolio_steps::{Household, household, portfolio, share},
};
use saffron_core::instrument::InstrumentKind;
use saffron_db::{
    breakdown::{self, Dimension, Source, Weight},
    instruments::{self, NewInstrument, NewListing},
};
use serde_json::{Value, json};

/// An instrument quoted in `currency` with one listing.
async fn held(
    market: &Market,
    kind: InstrumentKind,
    name: &str,
    symbol: &str,
    currency: &str,
) -> i64 {
    let new = NewInstrument {
        kind,
        name,
        isin: None,
        currency,
    };
    let listing = NewListing {
        provider: "yahoo",
        symbol,
        exchange: None,
        currency,
        timezone: None,
    };
    let now = "2026-11-25T12:00:00Z".parse().expect("timestamp");
    instruments::create(&market.app.state.pool, new, listing, now)
        .await
        .expect("the seeded instrument")
}

/// A portfolio with one account and `deposit` of cash.
async fn book(market: &Market, deposit_amount: &str) -> (Value, i64) {
    let portfolio = portfolio(&market.app, &market.admin, "Main").await;
    let account = book_steps::account(
        &market.app,
        &market.admin,
        &portfolio,
        json!({ "name": "Book", "kind": "book_entry", "tracks_cash": true }),
    )
    .await;
    book_steps::record(
        &market.app,
        &market.admin,
        &portfolio,
        deposit(account, "2026-11-19", deposit_amount),
    )
    .await;
    (portfolio, account)
}

/// Buys `quantity` of `instrument` at `price` on the day the fixture prices are.
async fn buy(
    market: &Market,
    portfolio: &Value,
    account: i64,
    instrument: i64,
    quantity: &str,
    price: &str,
) {
    let reply = market
        .app
        .post(&format!(
            "/api/portfolios/{}/transactions",
            portfolio.as_i64().expect("portfolio id")
        ))
        .cookie(&market.admin)
        .json(json!({
            "account_id": account,
            "instrument_id": instrument,
            "kind": "buy",
            "date": "2026-11-20",
            "quantity": quantity,
            "price": price,
            "fee": "0",
        }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.json());
}

/// `GET /api/portfolios/{id}/stress`.
async fn stress(market: &Market, portfolio: &Value) -> Value {
    with_cookie(market, &market.admin, portfolio).await
}

/// `GET /api/portfolios/{id}/stress` as the session in `cookie`.
async fn with_cookie(market: &Market, cookie: &str, portfolio: &Value) -> Value {
    let reply = market
        .app
        .get(&format!(
            "/api/portfolios/{}/stress",
            portfolio.as_i64().expect("portfolio id")
        ))
        .cookie(cookie)
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());
    reply.json()
}

/// `POST /api/portfolios/{id}/stress/shock`.
async fn shock(market: &Market, portfolio: &Value, body: Value) -> Reply {
    market
        .app
        .post(&format!(
            "/api/portfolios/{}/stress/shock",
            portfolio.as_i64().expect("portfolio id")
        ))
        .cookie(&market.admin)
        .json(body)
        .send()
        .await
}

/// The replay named `key`.
fn replay<'a>(view: &'a Value, key: &str) -> &'a Value {
    view["replays"]
        .as_array()
        .expect("the replays")
        .iter()
        .find(|replay| replay["key"] == key)
        .unwrap_or_else(|| panic!("no {key} replay in {view}"))
}

#[tokio::test]
async fn the_three_replays_match_hand_computed_losses() {
    let market = market().await;
    let (portfolio, account) = book(&market, "2000").await;
    let a = held(&market, InstrumentKind::Stock, "A", "A.HE", "EUR").await;
    let b = held(&market, InstrumentKind::Stock, "B", "B.HE", "EUR").await;
    for instrument in [a, b] {
        add_prices(
            &market.app,
            instrument,
            "EUR",
            &[("2026-11-19", "100"), ("2026-11-24", "100")],
        )
        .await;
    }
    // A halves in 2008, loses a third over the Covid fall, and a tenth in 2022.
    add_prices(
        &market.app,
        a,
        "EUR",
        &[
            ("2007-12-31", "100"),
            ("2008-12-31", "50"),
            ("2020-02-18", "100"),
            ("2020-03-23", "70"),
            ("2021-12-31", "100"),
            ("2022-12-30", "90"),
        ],
    )
    .await;
    // B loses a fifth in 2008, a tenth in the Covid fall, and a twentieth in 2022.
    add_prices(
        &market.app,
        b,
        "EUR",
        &[
            ("2007-12-31", "100"),
            ("2008-12-31", "80"),
            ("2020-02-18", "100"),
            ("2020-03-23", "90"),
            ("2021-12-31", "100"),
            ("2022-12-30", "95"),
        ],
    )
    .await;
    buy(&market, &portfolio, account, a, "10", "100").await;
    buy(&market, &portfolio, account, b, "10", "100").await;

    let view = stress(&market, &portfolio).await;

    assert_eq!(view["as_of"], "2026-11-25");
    assert_eq!(view["base_currency"], "EUR");
    let keys: Vec<&str> = view["replays"]
        .as_array()
        .expect("the replays")
        .iter()
        .map(|replay| replay["key"].as_str().expect("a key"))
        .collect();
    assert_eq!(keys, ["gfc_2008", "covid_2020", "rates_2022"]);

    // 1000 at -50% and 1000 at -20%: 700 of 2000.
    let gfc = replay(&view, "gfc_2008");
    assert_eq!(gfc["from"], "2008-01-01");
    assert_eq!(gfc["to"], "2008-12-31");
    assert_eq!(gfc["value"], "2000");
    assert_eq!(gfc["change"], "-700");
    assert_eq!(gfc["percent"], "-35");
    assert_eq!(gfc["stand_ins"], json!([]), "{gfc}");
    assert_eq!(gfc["unmeasured"], json!([]), "{gfc}");

    // 1000 at -30% and 1000 at -10%.
    let covid = replay(&view, "covid_2020");
    assert_eq!(covid["change"], "-400");
    assert_eq!(covid["percent"], "-20");
    // 1000 at -10% and 1000 at -5%: 7.5% of 2000.
    let rates = replay(&view, "rates_2022");
    assert_eq!(rates["from"], "2022-01-01");
    assert_eq!(rates["to"], "2022-12-31");
    assert_eq!(rates["change"], "-150");
    assert_eq!(rates["percent"], "-7.5");
    // The Covid fall is the peak-to-trough window, not a calendar year.
    assert_eq!(covid["from"], "2020-02-19");
    assert_eq!(covid["to"], "2020-03-23");
}

#[tokio::test]
async fn a_replay_converts_foreign_closes_and_leaves_cash_alone() {
    let market = market().await;
    let (portfolio, account) = book(&market, "2000").await;
    // A euro buys one dollar today, so the dollar holding is worth 1000 euro.
    add_fx(
        &market.app,
        "USD",
        &[("2026-11-24", "1"), ("2026-11-25", "1")],
    )
    .await;
    // Inside the window a euro buys 1.25 dollars at its start and one at its
    // end, so the dollar rises a quarter against the euro.
    add_fx(
        &market.app,
        "USD",
        &[("2007-12-31", "1.25"), ("2008-12-31", "1")],
    )
    .await;
    let stock = held(&market, InstrumentKind::Stock, "Dollars", "USD.HE", "USD").await;
    add_prices(
        &market.app,
        stock,
        "USD",
        &[
            ("2007-12-31", "100"),
            ("2008-12-31", "100"),
            ("2026-11-19", "100"),
            ("2026-11-24", "100"),
        ],
    )
    .await;
    buy(&market, &portfolio, account, stock, "10", "100").await;

    let view = stress(&market, &portfolio).await;

    // The dollar price never moved, but 100 dollars are 80 euro at the window's
    // start and 100 at its end: the holding gains a quarter in the base
    // currency. The 1000 of cash counts in the value and does not move.
    let gfc = replay(&view, "gfc_2008");
    assert_eq!(gfc["value"], "2000", "{gfc}");
    assert_eq!(gfc["change"], "250", "{gfc}");
    assert_eq!(gfc["percent"], "12.5", "{gfc}");
    assert_eq!(gfc["unmeasured"], json!([]), "{gfc}");
}

#[tokio::test]
async fn an_overdrawn_book_reads_the_loss_against_what_it_holds() {
    let market = market().await;
    let (portfolio, account) = book(&market, "2000").await;
    let stock = held(&market, InstrumentKind::Stock, "Held", "HELD.HE", "EUR").await;
    add_prices(
        &market.app,
        stock,
        "EUR",
        &[
            ("2007-12-31", "100"),
            ("2008-12-31", "50"),
            ("2026-11-19", "200"),
            ("2026-11-24", "200"),
        ],
    )
    .await;
    // The whole deposit goes into the stock, and a withdrawal leaves the cash
    // overdrawn, as an imported book can.
    buy(&market, &portfolio, account, stock, "10", "200").await;
    book_steps::record(
        &market.app,
        &market.admin,
        &portfolio,
        json!({
            "account_id": account,
            "kind": "withdrawal",
            "date": "2026-11-21",
            "amount": "500",
            "fee": "0",
        }),
    )
    .await;

    let view = stress(&market, &portfolio).await;

    // The stock is worth 2000 and the book 1500; the half it lost is 1000, a
    // half of what it held rather than two thirds of the net value.
    let gfc = replay(&view, "gfc_2008");
    assert_eq!(gfc["value"], "2000", "{gfc}");
    assert_eq!(gfc["change"], "-1000", "{gfc}");
    assert_eq!(gfc["percent"], "-50", "{gfc}");
}

#[tokio::test]
async fn a_late_year_still_measures_the_2008_stand_in() {
    let (market, portfolio, _, admin) = late_year().await;

    let view = with_cookie(&market, &admin, &portfolio).await;

    assert_measured_on_the_stand_in(&view);
}

#[tokio::test]
async fn a_narrow_series_already_cached_is_widened_for_a_window_that_needs_more() {
    let (market, portfolio, young, admin) = late_year().await;
    // The odds read only the last twenty years, so on this day their fetch
    // starts after the 2008 window's entering close and warms the cache with a
    // series too narrow for the replay.
    let odds = market
        .app
        .get(&format!(
            "/api/portfolios/{}/instruments/{young}/odds",
            portfolio.as_i64().expect("portfolio id")
        ))
        .cookie(&admin)
        .send()
        .await;
    assert_eq!(odds.status, StatusCode::OK, "{}", odds.json());

    let view = with_cookie(&market, &admin, &portfolio).await;

    // The cached series is widened rather than read too short.
    assert_measured_on_the_stand_in(&view);
}

/// A fund with no old prices on a day two years on, its stand-in chosen, and a
/// fresh session as the jump ends the first one.
async fn late_year() -> (Market, Value, i64, String) {
    let market = market().await;
    let (portfolio, account) = book(&market, "1000").await;
    let young = held(&market, InstrumentKind::Fund, "Young", "YOUNG.F", "EUR").await;
    add_prices(
        &market.app,
        young,
        "EUR",
        &[("2026-11-19", "100"), ("2026-11-24", "100")],
    )
    .await;
    buy(&market, &portfolio, account, young, "10", "100").await;
    let reply = market
        .app
        .call(Method::PUT, &format!("/api/instruments/{young}/stand-in"))
        .cookie(&market.admin)
        .json(json!({ "symbol": "DEEP.HE" }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());
    // Two years on, the twenty-year odds span no longer reaches 2007.
    market
        .app
        .advance(jiff::SignedDuration::from_hours(24 * 730));
    let admin = market
        .app
        .login("admin", common::ADMIN_PASSWORD)
        .await
        .session_cookie()
        .expect("a session cookie");
    (market, portfolio, young, admin)
}

/// The 2008 replay measured the fund on its stand-in.
fn assert_measured_on_the_stand_in(view: &Value) {
    let gfc = replay(view, "gfc_2008");
    assert_eq!(gfc["unmeasured"], json!([]), "{gfc}");
    assert_eq!(
        gfc["stand_ins"],
        json!([{ "name": "Young", "symbol": "DEEP.HE" }]),
        "{gfc}"
    );
}

#[tokio::test]
async fn a_short_history_replays_on_the_labelled_stand_in() {
    let market = market().await;
    let (portfolio, account) = book(&market, "3000").await;
    let old = held(&market, InstrumentKind::Stock, "Old", "OLD.HE", "EUR").await;
    let young = held(&market, InstrumentKind::Fund, "Young", "YOUNG.F", "EUR").await;
    for instrument in [old, young] {
        add_prices(
            &market.app,
            instrument,
            "EUR",
            &[("2026-11-19", "100"), ("2026-11-24", "100")],
        )
        .await;
    }
    add_prices(
        &market.app,
        old,
        "EUR",
        &[("2007-12-31", "100"), ("2008-12-31", "50")],
    )
    .await;
    buy(&market, &portfolio, account, old, "20", "100").await;
    buy(&market, &portfolio, account, young, "10", "100").await;
    // The young fund has no history before today, so its chosen stand-in fills
    // 2008; the stand-in's own series is flat, so it moves nothing.
    let reply = market
        .app
        .call(Method::PUT, &format!("/api/instruments/{young}/stand-in"))
        .cookie(&market.admin)
        .json(json!({ "symbol": "DEEP.HE" }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());

    let view = stress(&market, &portfolio).await;

    // The old stock's 2000 at -50%; the young fund's 1000 moved nothing.
    let gfc = replay(&view, "gfc_2008");
    assert_eq!(gfc["value"], "3000");
    assert_eq!(gfc["change"], "-1000");
    assert_eq!(
        gfc["stand_ins"],
        json!([{ "name": "Young", "symbol": "DEEP.HE" }]),
        "{gfc}"
    );
    assert_eq!(gfc["unmeasured"], json!([]));
}

#[tokio::test]
async fn a_holding_no_history_can_measure_is_named() {
    let market = market().await;
    let (portfolio, account) = book(&market, "2000").await;
    let known = held(&market, InstrumentKind::Stock, "Known", "KNOWN.HE", "EUR").await;
    let blind = held(&market, InstrumentKind::Stock, "Blind", "BLIND.HE", "EUR").await;
    for instrument in [known, blind] {
        add_prices(
            &market.app,
            instrument,
            "EUR",
            &[("2026-11-19", "100"), ("2026-11-24", "100")],
        )
        .await;
    }
    add_prices(
        &market.app,
        known,
        "EUR",
        &[("2007-12-31", "100"), ("2008-12-31", "50")],
    )
    .await;
    buy(&market, &portfolio, account, known, "10", "100").await;
    buy(&market, &portfolio, account, blind, "10", "100").await;
    // The stand-in the blind stock names serves no 2008 history either.
    let reply = market
        .app
        .call(Method::PUT, &format!("/api/instruments/{blind}/stand-in"))
        .cookie(&market.admin)
        .json(json!({ "symbol": "NOKIA.HE" }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());

    let view = stress(&market, &portfolio).await;

    let gfc = replay(&view, "gfc_2008");
    // Only the measured half moves; the blind half is named, not invented.
    assert_eq!(gfc["value"], "2000");
    assert_eq!(gfc["change"], "-500");
    assert_eq!(gfc["unmeasured"], json!(["Blind"]), "{gfc}");
    assert_eq!(gfc["stand_ins"], json!([]), "{gfc}");
}

#[tokio::test]
async fn a_currency_shock_hits_only_that_currency() {
    let market = market().await;
    let (portfolio, account) = book(&market, "2000").await;
    add_fx(
        &market.app,
        "USD",
        &[("2026-11-24", "1"), ("2026-11-25", "1")],
    )
    .await;
    let euros = held(&market, InstrumentKind::Stock, "Euros", "EURO.HE", "EUR").await;
    let dollars = held(&market, InstrumentKind::Stock, "Dollars", "USD.HE", "USD").await;
    for (instrument, currency) in [(euros, "EUR"), (dollars, "USD")] {
        add_prices(
            &market.app,
            instrument,
            currency,
            &[("2026-11-19", "100"), ("2026-11-24", "100")],
        )
        .await;
    }
    buy(&market, &portfolio, account, euros, "10", "100").await;
    buy(&market, &portfolio, account, dollars, "10", "100").await;
    let reply = shock(
        &market,
        &portfolio,
        json!({ "kind": "currency", "key": "USD", "shock": "-15" }),
    )
    .await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());
    let view = reply.json();
    assert_eq!(view["kind"], "currency");
    assert_eq!(view["shock"], "-15");
    assert_eq!(view["value"], "2000");
    // Only the dollar half is exposed.
    assert_eq!(view["exposed"], "1000", "{view}");
    assert_eq!(view["exposed_percent"], "50");
    assert_eq!(view["change"], "-150");
    assert_eq!(view["percent"], "-7.5");
    // Both listings are European, whatever currency they are quoted in.
    let region = shock(
        &market,
        &portfolio,
        json!({ "kind": "region", "key": "europe", "shock": "-20" }),
    )
    .await
    .json();
    assert_eq!(region["exposed"], "2000", "{region}");
    assert_eq!(region["change"], "-400", "{region}");
    // A bucket the portfolio does not hold moves nothing.
    let absent = shock(
        &market,
        &portfolio,
        json!({ "kind": "sector", "key": "energy", "shock": "-20" }),
    )
    .await
    .json();
    assert_eq!(absent["exposed"], "0", "{absent}");
    assert_eq!(absent["change"], "0");
    // A key the map does not hold is named as unknown, not read as empty.
    assert_eq!(absent["known"], json!(false), "{absent}");
    assert_eq!(region["known"], json!(true), "{region}");
}

#[tokio::test]
async fn a_sector_shock_hits_only_that_sector() {
    let market = market().await;
    let (portfolio, account) = book(&market, "2000").await;
    let stock = held(&market, InstrumentKind::Stock, "Plain", "PLAIN.HE", "EUR").await;
    let fund = held(&market, InstrumentKind::Fund, "Tech", "TECH.F", "EUR").await;
    for instrument in [stock, fund] {
        add_prices(
            &market.app,
            instrument,
            "EUR",
            &[("2026-11-19", "100"), ("2026-11-24", "100")],
        )
        .await;
    }
    let weight = |dimension, key: &str| Weight {
        dimension,
        key: key.to_owned(),
        weight: "100".parse().expect("decimal"),
        source: Source::Hand,
        as_of: None,
    };
    breakdown::replace(
        &market.app.state.pool,
        fund,
        &[Dimension::Sector, Dimension::Currency],
        &[
            weight(Dimension::Sector, "technology"),
            weight(Dimension::Currency, "EUR"),
        ],
    )
    .await
    .expect("the fund's breakdown");
    buy(&market, &portfolio, account, stock, "10", "100").await;
    buy(&market, &portfolio, account, fund, "10", "100").await;

    let view = shock(
        &market,
        &portfolio,
        json!({ "kind": "sector", "key": "technology", "shock": "-20" }),
    )
    .await
    .json();

    // The fund's half is all technology, so only it is exposed.
    assert_eq!(view["known"], json!(true), "{view}");
    assert_eq!(view["exposed"], "1000", "{view}");
    assert_eq!(view["exposed_percent"], "50");
    assert_eq!(view["change"], "-200", "{view}");
    assert_eq!(view["percent"], "-10", "{view}");
}

#[tokio::test]
async fn a_bad_shock_is_refused() {
    let market = market().await;
    let (portfolio, _) = book(&market, "1000").await;

    let reply = shock(
        &market,
        &portfolio,
        json!({ "kind": "planet", "key": "mars", "shock": "-15" }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.json());
    assert_eq!(reply.json()["error"], "invalid_shock");
    // A shock beyond a total loss or a doubling is not a stress test.
    let reply = shock(
        &market,
        &portfolio,
        json!({ "kind": "region", "key": "europe", "shock": "-101" }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.json());
    let reply = shock(
        &market,
        &portfolio,
        json!({ "kind": "region", "key": "europe", "shock": "x" }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.json());
    // A body with a field that is not one of the three is refused, not ignored.
    let reply = shock(
        &market,
        &portfolio,
        json!({ "kind": "region", "key": "europe", "shock": "-15", "why": "war" }),
    )
    .await;
    assert_eq!(
        reply.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        reply.json()
    );
}

#[tokio::test]
async fn a_viewer_reads_the_replays_but_may_not_run_a_shock() {
    let Household { app, admin, member } = household().await;
    let portfolio = portfolio(&app, &admin, "Home").await;
    share(&app, &admin, &portfolio, "member", "viewer").await;
    let path = format!("/api/portfolios/{portfolio}/stress");

    let read = app.get(&path).cookie(&member).send().await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.json());
    assert!(read.json()["replays"].is_array());

    let write = app
        .post(&format!("{path}/shock"))
        .cookie(&member)
        .json(json!({ "kind": "region", "key": "europe", "shock": "-20" }))
        .send()
        .await;
    assert_eq!(write.status, StatusCode::FORBIDDEN, "{}", write.json());
}
