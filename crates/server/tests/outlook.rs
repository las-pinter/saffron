//! AI outlooks over HTTP, against a mock provider: the nine probabilities are
//! stored, an unreadable answer is retried once and dropped, privacy keeps
//! amounts out of the prompt, the day slot holds, and the budget and cap are
//! enforced.

mod common;

use std::sync::{Arc, Mutex, PoisonError};

use axum::{
    Router,
    extract::State,
    http::{Method, StatusCode, header},
    response::IntoResponse,
    routing::post,
};
use common::{
    TestApp,
    instrument_steps::Market,
    instrument_steps::market,
    market_steps::{add_fx, add_prices},
};
use saffron_core::instrument::InstrumentKind;
use saffron_db::{
    instruments::{self, NewInstrument, NewListing},
    outlooks,
};
use serde_json::{Value, json};

/// The request bodies the mock provider received.
type Seen = Arc<Mutex<Vec<String>>>;
/// The answers the mock provider sends, in order; the last one repeats.
type Replies = Arc<Mutex<Vec<String>>>;

async fn chat(State((seen, replies)): State<(Seen, Replies)>, body: String) -> impl IntoResponse {
    seen.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(body);
    let content = {
        let mut replies = replies.lock().unwrap_or_else(PoisonError::into_inner);
        if replies.len() > 1 {
            replies.remove(0)
        } else {
            replies.first().cloned().unwrap_or_default()
        }
    };
    let body = json!({
        "model": "gpt-4.1",
        "choices": [{ "message": { "role": "assistant", "content": content } }],
        "usage": { "prompt_tokens": 100, "completion_tokens": 50 },
    })
    .to_string();
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        body,
    )
}

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind the mock");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{address}")
}

struct Fixture {
    app: TestApp,
    cookie: String,
    portfolio: i64,
    nokia: i64,
    world: i64,
    seen: Seen,
    /// The market stand-in stops when dropped, so the app needs it kept alive.
    #[allow(dead_code)]
    market: Market,
}

/// A valid outlook answer with nine probabilities.
fn outlook_answer() -> String {
    json!({
        "risks": ["Rates stay high", "The euro strengthens"],
        "scenarios": {
            "bull": "Orders keep growing.",
            "base": "The price holds its range.",
            "bear": "Margins fall with demand.",
        },
        "probabilities": [
            {"years": 1, "positive": 0.62, "beats_benchmark": 0.55, "falls_20": 0.18},
            {"years": 3, "positive": 0.66, "beats_benchmark": 0.5, "falls_20": 0.3},
            {"years": 5, "positive": 0.7, "beats_benchmark": 0.52, "falls_20": 0.4},
        ],
    })
    .to_string()
}

async fn fixture_with(replies: &[String], settings: Value) -> Fixture {
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let replies: Replies = Arc::new(Mutex::new(replies.to_vec()));
    let mock = Router::new()
        .route("/chat/completions", post(chat))
        .with_state((Arc::clone(&seen), Arc::clone(&replies)));
    let base = serve(mock).await;
    let market = market().await;
    let app = market.app.clone();
    let cookie = market.admin.clone();
    let mut body = json!({
        "ai_provider": "openai",
        "ai_openai_base": base,
        "ai_openai_model": "gpt-4.1",
    });
    for (key, value) in settings.as_object().into_iter().flatten() {
        body[key] = value.clone();
    }
    let configured = app
        .call(Method::PATCH, "/api/settings")
        .cookie(&cookie)
        .json(body)
        .send()
        .await;
    assert_eq!(configured.status, StatusCode::OK, "{:?}", configured.json());
    let portfolio = common::portfolio_steps::portfolio(&app, &cookie, "Home")
        .await
        .as_i64()
        .expect("portfolio id");
    let nokia = instrument(&app, "Nokia", "NOKIA.HE", None).await;
    let world = instrument(&app, "World", "WORLD.DE", Some("IE00B4L5Y983")).await;
    let benchmark = app
        .call(
            Method::PUT,
            &format!("/api/portfolios/{portfolio}/benchmark"),
        )
        .cookie(&cookie)
        .json(json!({ "instrument_id": world }))
        .send()
        .await;
    assert_eq!(benchmark.status, StatusCode::OK, "{:?}", benchmark.json());
    add_prices(
        &app,
        nokia,
        "EUR",
        &[("2025-11-25", "50"), ("2026-11-25", "60")],
    )
    .await;
    add_prices(
        &app,
        world,
        "EUR",
        &[("2025-11-25", "98"), ("2026-11-25", "100")],
    )
    .await;
    Fixture {
        app,
        cookie,
        portfolio,
        nokia,
        world,
        seen,
        market,
    }
}

async fn instrument(app: &TestApp, name: &str, symbol: &str, isin: Option<&str>) -> i64 {
    instruments::create(
        &app.state.pool,
        NewInstrument {
            kind: InstrumentKind::Stock,
            name,
            isin,
            currency: "EUR",
        },
        NewListing {
            provider: "yahoo",
            symbol,
            exchange: None,
            currency: "EUR",
            timezone: None,
        },
        "2026-11-20T09:00:00Z".parse().expect("time"),
    )
    .await
    .expect("the instrument")
}

async fn ask(fixture: &Fixture) -> Value {
    fixture
        .app
        .call(
            Method::POST,
            &format!(
                "/api/portfolios/{}/instruments/{}/outlook",
                fixture.portfolio, fixture.nokia
            ),
        )
        .cookie(&fixture.cookie)
        .send()
        .await
        .json()
}

#[tokio::test]
async fn an_outlook_stores_nine_probabilities() {
    let fixture = fixture_with(&[outlook_answer()], json!({})).await;

    let outlook = ask(&fixture).await;

    assert_eq!(outlook["risks"].as_array().expect("risks").len(), 2);
    assert_eq!(outlook["bull"], json!("Orders keep growing."));
    let horizons = outlook["horizons"].as_array().expect("horizons");
    assert_eq!(horizons.len(), 3, "{outlook}");
    for (horizon, years) in horizons.iter().zip([1, 3, 5]) {
        assert_eq!(horizon["years"], json!(years));
        for key in ["positive", "beats_benchmark", "falls_20"] {
            let value = horizon[key].as_f64().expect("a probability");
            assert!((0.0..=1.0).contains(&value), "{key} = {value}");
        }
    }
    assert_eq!(outlook["stand_in_symbol"], json!(null));
    let stored = outlooks::latest(&fixture.app.state.pool, fixture.portfolio, fixture.nokia)
        .await
        .expect("the read")
        .expect("a stored outlook");
    assert_eq!(stored.price, "60");
    assert_eq!(stored.price_date, "2026-11-25");
    assert_eq!(stored.benchmark_price, "100");
    assert_eq!(stored.benchmark_price_date, "2026-11-25");
    assert_eq!(stored.horizons[2].years, 5);
    assert_eq!(stored.horizons[0].periods, 1, "the odds snapshot is kept");
    assert_eq!(stored.horizons[0].source, "instrument");
    assert_eq!(stored.horizons[0].stand_in_symbol, None);

    let shown = fixture
        .app
        .get(&format!(
            "/api/portfolios/{}/instruments/{}/outlook",
            fixture.portfolio, fixture.nokia
        ))
        .cookie(&fixture.cookie)
        .send()
        .await;
    assert_eq!(shown.status, StatusCode::OK);
    assert_eq!(shown.json()["id"], outlook["id"]);
}

/// An answer whose 1-year chance of a 20% fall is `falls_20`; the longer
/// horizons stay high, so only the 1-year figure decides.
fn falling_answer(falls_20: f64) -> String {
    let mut answer: Value = serde_json::from_str(&outlook_answer()).expect("the answer");
    answer["probabilities"][0]["falls_20"] = json!(falls_20);
    answer["probabilities"][1]["falls_20"] = json!(0.9);
    answer["probabilities"][2]["falls_20"] = json!(0.95);
    answer.to_string()
}

/// The outlook-fall alerts stored, with their grade, value, and instrument.
async fn outlook_alerts(fixture: &Fixture) -> Vec<(String, String, Option<i64>)> {
    sqlx::query_as(
        "SELECT a.grade, a.value, a.instrument_id FROM alerts a
         JOIN alert_rules r ON r.id = a.rule_id WHERE r.kind = 'outlook_fall'",
    )
    .fetch_all(&fixture.app.state.pool)
    .await
    .expect("the outlook alerts")
}

#[tokio::test]
async fn a_likely_one_year_fall_raises_a_watched_alert() {
    let fixture = fixture_with(&[falling_answer(0.62)], json!({})).await;

    ask(&fixture).await;

    assert_eq!(
        outlook_alerts(&fixture).await,
        [("watch".to_owned(), "62".to_owned(), Some(fixture.nokia))]
    );
}

#[tokio::test]
async fn a_one_year_fall_at_or_below_the_threshold_raises_nothing() {
    let fixture = fixture_with(&[falling_answer(0.5)], json!({})).await;

    ask(&fixture).await;

    assert_eq!(outlook_alerts(&fixture).await, []);
}

#[tokio::test]
async fn an_instrument_without_an_outlook_answers_not_found() {
    let fixture = fixture_with(&[outlook_answer()], json!({})).await;

    let shown = fixture
        .app
        .get(&format!(
            "/api/portfolios/{}/instruments/{}/outlook",
            fixture.portfolio, fixture.nokia
        ))
        .cookie(&fixture.cookie)
        .send()
        .await;

    assert_eq!(shown.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_outlook_on_the_benchmark_is_refused() {
    let fixture = fixture_with(&[outlook_answer()], json!({})).await;
    let refused = fixture
        .app
        .call(
            Method::POST,
            &format!(
                "/api/portfolios/{}/instruments/{}/outlook",
                fixture.portfolio, fixture.world
            ),
        )
        .cookie(&fixture.cookie)
        .send()
        .await;

    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(refused.json()["error"], json!("outlook_benchmark"));
    assert!(
        fixture
            .seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty(),
        "the refusal spends nothing"
    );
}

#[tokio::test]
async fn an_unreadable_answer_is_asked_twice_then_dropped() {
    let fixture = fixture_with(
        &["not json".to_owned(), "still not json".to_owned()],
        json!({}),
    )
    .await;

    let refused = fixture
        .app
        .call(
            Method::POST,
            &format!(
                "/api/portfolios/{}/instruments/{}/outlook",
                fixture.portfolio, fixture.nokia
            ),
        )
        .cookie(&fixture.cookie)
        .send()
        .await;

    assert_eq!(refused.status, StatusCode::BAD_GATEWAY);
    assert_eq!(refused.json()["error"], json!("outlook_unreadable"));
    assert_eq!(
        fixture
            .seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len(),
        2,
        "the answer is asked for twice"
    );
    assert!(
        outlooks::latest(&fixture.app.state.pool, fixture.portfolio, fixture.nokia)
            .await
            .expect("the read")
            .is_none(),
        "an unreadable answer is not stored"
    );
    let dropped: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ai_calls WHERE error_code = 'outlook_unreadable'")
            .fetch_one(&fixture.app.state.pool)
            .await
            .expect("count");
    assert_eq!(dropped, 1, "the dropped answer is logged under its purpose");
}

#[tokio::test]
async fn the_switch_off_offers_no_search() {
    let fixture = fixture_with(&[outlook_answer()], json!({})).await;

    ask(&fixture).await;

    let seen = fixture
        .seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .join("\n");
    assert!(!seen.contains("\"tools\""), "{seen}");
}

#[tokio::test]
async fn an_exa_key_offers_the_search_tool() {
    let fixture = fixture_with(
        &[outlook_answer()],
        json!({ "ai_scheduled_search": true, "ai_exa_key": "exa-key" }),
    )
    .await;

    ask(&fixture).await;

    let seen = fixture
        .seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .join("\n");
    assert!(seen.contains("\"tools\""), "{seen}");
    assert!(seen.contains("web_search"), "{seen}");
}

#[tokio::test]
async fn an_unreadable_first_answer_is_asked_again() {
    let fixture = fixture_with(&["not json".to_owned(), outlook_answer()], json!({})).await;

    let outlook = ask(&fixture).await;

    assert_eq!(
        outlook["horizons"].as_array().expect("horizons").len(),
        3,
        "{outlook}"
    );
    assert_eq!(
        fixture
            .seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len(),
        2
    );
}

#[tokio::test]
async fn privacy_keeps_amounts_out_of_the_prompt() {
    let fixture = fixture_with(&[outlook_answer()], json!({})).await;
    let saved = fixture
        .app
        .call(Method::PATCH, "/api/ai/privacy")
        .cookie(&fixture.cookie)
        .json(json!({ "enabled": true }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());

    ask(&fixture).await;

    let seen = fixture
        .seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .join("\n");
    assert!(!seen.contains("\"Price: 60.00 EUR"), "{seen}");
    assert!(!seen.contains("60.00 EUR"), "{seen}");
    // The percentages are public market facts and stay.
    assert!(seen.contains("ended above their start"), "{seen}");
}

#[tokio::test]
async fn a_short_history_uses_the_stand_in() {
    let fixture = fixture_with(&[outlook_answer()], json!({})).await;
    let chosen = fixture
        .app
        .call(
            Method::PUT,
            &format!("/api/instruments/{}/stand-in", fixture.nokia),
        )
        .cookie(&fixture.cookie)
        .json(json!({ "symbol": "DEEP.HE" }))
        .send()
        .await;
    assert_eq!(chosen.status, StatusCode::OK, "{:?}", chosen.json());

    ask(&fixture).await;

    let stored = outlooks::latest(&fixture.app.state.pool, fixture.portfolio, fixture.nokia)
        .await
        .expect("the read")
        .expect("a stored outlook");
    let five = &stored.horizons[2];
    assert_eq!(five.years, 5);
    assert_eq!(five.source, "stand_in");
    assert_eq!(five.stand_in_symbol.as_deref(), Some("DEEP.HE"));
    assert!(five.periods > 0);
    let seen = fixture
        .seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .join("\n");
    assert!(
        seen.contains("These figures are based on DEEP.HE, not this instrument."),
        "{seen}"
    );
}

#[tokio::test]
async fn a_viewer_reads_the_outlook_but_cannot_ask() {
    let fixture = fixture_with(&[outlook_answer()], json!({})).await;
    ask(&fixture).await;
    fixture.app.create_user(&fixture.cookie, "member").await;
    let shared = fixture
        .app
        .call(
            Method::POST,
            &format!("/api/portfolios/{}/shares", fixture.portfolio),
        )
        .cookie(&fixture.cookie)
        .json(json!({ "username": "member", "role": "viewer" }))
        .send()
        .await;
    assert_eq!(shared.status, StatusCode::NO_CONTENT, "{:?}", shared.json());
    let member = fixture
        .app
        .login("member", common::USER_PASSWORD)
        .await
        .session_cookie()
        .expect("a session");

    let write = fixture
        .app
        .call(
            Method::POST,
            &format!(
                "/api/portfolios/{}/instruments/{}/outlook",
                fixture.portfolio, fixture.nokia
            ),
        )
        .cookie(&member)
        .send()
        .await;
    let read = fixture
        .app
        .get(&format!(
            "/api/portfolios/{}/instruments/{}/outlook",
            fixture.portfolio, fixture.nokia
        ))
        .cookie(&member)
        .send()
        .await;

    assert_eq!(write.status, StatusCode::FORBIDDEN);
    assert_eq!(read.status, StatusCode::OK);
    assert_eq!(
        fixture
            .seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len(),
        1,
        "the refused request spends nothing"
    );
}

#[tokio::test]
async fn a_second_outlook_on_the_same_day_is_refused_before_spending() {
    let fixture = fixture_with(&[outlook_answer()], json!({})).await;
    ask(&fixture).await;

    let refused = fixture
        .app
        .call(
            Method::POST,
            &format!(
                "/api/portfolios/{}/instruments/{}/outlook",
                fixture.portfolio, fixture.nokia
            ),
        )
        .cookie(&fixture.cookie)
        .send()
        .await;

    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(refused.json()["error"], json!("outlook_exists"));
    assert_eq!(
        fixture
            .seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len(),
        1,
        "the second press spends nothing"
    );
}

#[tokio::test]
async fn the_outlook_uses_its_own_reply_budget() {
    let fixture = fixture_with(
        &[outlook_answer()],
        json!({ "ai_reply_budget_outlook": "900" }),
    )
    .await;

    ask(&fixture).await;

    let seen = fixture
        .seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .join("\n");
    assert!(seen.contains("\"max_tokens\":900"), "{seen}");
}

#[tokio::test]
async fn a_spent_cap_refuses_the_outlook_before_the_provider() {
    let fixture = fixture_with(&[outlook_answer()], json!({ "ai_cap_eur": "0" })).await;

    let refused = fixture
        .app
        .call(
            Method::POST,
            &format!(
                "/api/portfolios/{}/instruments/{}/outlook",
                fixture.portfolio, fixture.nokia
            ),
        )
        .cookie(&fixture.cookie)
        .send()
        .await;

    assert_eq!(refused.status, StatusCode::PAYMENT_REQUIRED);
    assert_eq!(refused.json()["error"], json!("ai_cap_reached"));
    assert!(
        fixture
            .seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty(),
        "no request reaches the provider"
    );
}

/// A stored horizon with hand-set data odds and probabilities.
fn stored_horizon(
    years: i64,
    periods: usize,
    positive_percent: &str,
    beat: Option<(&str, usize)>,
    fell_percent: &str,
    probabilities: (f64, f64, f64),
) -> saffron_db::outlooks::Horizon {
    saffron_db::outlooks::Horizon {
        years,
        periods,
        positive_percent: positive_percent.to_owned(),
        beat_percent: beat.map(|(percent, _)| percent.to_owned()),
        beat_periods: beat.map(|(_, periods)| periods),
        fell_percent: fell_percent.to_owned(),
        best_percent: None,
        median_percent: None,
        worst_percent: None,
        source: "instrument".to_owned(),
        stand_in_symbol: None,
        positive: probabilities.0,
        beats_benchmark: probabilities.1,
        falls_20: probabilities.2,
    }
}

#[tokio::test]
async fn a_passed_horizon_shows_both_brier_scores() {
    let fixture = fixture_with(&[outlook_answer()], json!({})).await;
    // The instrument returns 20% and dips 20% inside; the benchmark returns 10%.
    add_prices(
        &fixture.app,
        fixture.nokia,
        "EUR",
        &[
            ("2025-01-02", "100"),
            ("2025-06-02", "80"),
            ("2026-01-02", "120"),
        ],
    )
    .await;
    add_prices(
        &fixture.app,
        fixture.world,
        "EUR",
        &[("2025-01-02", "100"), ("2026-01-02", "110")],
    )
    .await;
    store_outlook(
        &fixture,
        vec![
            stored_horizon(1, 2, "60", Some(("50", 2)), "30", (0.9, 0.4, 0.2)),
            stored_horizon(3, 0, "0", None, "0", (0.6, 0.5, 0.3)),
            stored_horizon(5, 0, "0", None, "0", (0.7, 0.5, 0.4)),
        ],
    )
    .await;

    let shown = fixture
        .app
        .get(&format!(
            "/api/portfolios/{}/instruments/{}/outlook",
            fixture.portfolio, fixture.nokia
        ))
        .cookie(&fixture.cookie)
        .send()
        .await
        .json();

    let one = &shown["horizons"][0];
    assert_eq!(one["score"]["as_of"], json!("2026-01-02"));
    assert_eq!(one["score"]["instrument_percent"], json!("20"));
    assert_eq!(one["score"]["benchmark_percent"], json!("10"));
    // 0.9, 0.4, and 0.2 against 1, 1, and 1.
    assert_eq!(
        one["score"]["ai"],
        json!({ "positive": 0.01, "beats_benchmark": 0.36, "falls_20": 0.64 })
    );
    // The stored data odds, 60%, 50%, and 30%, against the same outcomes.
    assert_eq!(
        one["score"]["data"],
        json!({ "positive": 0.16, "beats_benchmark": 0.25, "falls_20": 0.49 })
    );
    assert_eq!(shown["horizons"][1]["score"], json!(null));
    assert_eq!(shown["horizons"][2]["score"], json!(null));
}

/// Stores an outlook anchored on 2025-01-02 with the given horizons, both
/// prices in `currency`.
async fn store_outlook_in(
    fixture: &Fixture,
    currency: &str,
    horizons: Vec<saffron_db::outlooks::Horizon>,
) {
    let new = outlooks::NewOutlook {
        portfolio_id: fixture.portfolio,
        instrument_id: fixture.nokia,
        user_id: None,
        risks: vec!["Rates stay high".to_owned()],
        bull: "Orders grow.".to_owned(),
        base: "Flat.".to_owned(),
        bear: "Margins fall.".to_owned(),
        price: "100".to_owned(),
        price_date: "2025-01-02".to_owned(),
        currency: currency.to_owned(),
        benchmark_instrument_id: fixture.world,
        benchmark_price: "100".to_owned(),
        benchmark_price_date: "2025-01-02".to_owned(),
        benchmark_currency: currency.to_owned(),
        stand_in_symbol: None,
        asked_at: "2025-01-02T10:00:00Z".to_owned(),
        asked_on: "2025-01-02".to_owned(),
        model: "gpt-4.1".to_owned(),
        horizons,
    };
    outlooks::insert(&fixture.app.state.pool, &new)
        .await
        .expect("the stored outlook")
        .expect("a free day slot");
}

async fn store_outlook(fixture: &Fixture, horizons: Vec<saffron_db::outlooks::Horizon>) {
    store_outlook_in(fixture, "EUR", horizons).await;
}

async fn shown(fixture: &Fixture) -> Value {
    fixture
        .app
        .get(&format!(
            "/api/portfolios/{}/instruments/{}/outlook",
            fixture.portfolio, fixture.nokia
        ))
        .cookie(&fixture.cookie)
        .send()
        .await
        .json()
}

#[tokio::test]
async fn a_horizon_without_a_close_near_its_end_is_unscored() {
    let fixture = fixture_with(&[outlook_answer()], json!({})).await;
    // The fixture's closes are November, more than a week from the anniversary.
    store_outlook(
        &fixture,
        vec![stored_horizon(
            1,
            2,
            "60",
            Some(("50", 2)),
            "30",
            (0.9, 0.4, 0.2),
        )],
    )
    .await;

    let view = shown(&fixture).await;

    assert_eq!(view["horizons"][0]["score"], json!(null), "{view}");
}

#[tokio::test]
async fn data_scores_are_null_when_the_snapshot_measured_no_periods() {
    let fixture = fixture_with(&[outlook_answer()], json!({})).await;
    add_prices(
        &fixture.app,
        fixture.nokia,
        "EUR",
        &[
            ("2025-01-02", "100"),
            ("2025-06-02", "80"),
            ("2026-01-02", "120"),
        ],
    )
    .await;
    add_prices(
        &fixture.app,
        fixture.world,
        "EUR",
        &[("2025-01-02", "100"), ("2026-01-02", "110")],
    )
    .await;
    store_outlook(
        &fixture,
        vec![stored_horizon(1, 0, "0", None, "0", (0.9, 0.4, 0.2))],
    )
    .await;

    let view = shown(&fixture).await;

    let score = &view["horizons"][0]["score"];
    assert_eq!(score["instrument_percent"], json!("20"), "{view}");
    assert_eq!(score["data"], json!(null), "{view}");
    assert_eq!(
        score["ai"],
        json!({ "positive": 0.01, "beats_benchmark": 0.36, "falls_20": 0.64 })
    );
}

#[tokio::test]
async fn a_foreign_currency_score_converts_on_each_price_day() {
    let fixture = fixture_with(&[outlook_answer()], json!({})).await;
    // USD per euro. 100 USD is 90.91 EUR at the start; 120 USD is 96 EUR at the
    // end, so the instrument returns 5.6%; 110 USD is 88 EUR, so the benchmark
    // returns -3.2%. The dip to 80 USD is 66.67 EUR, below the 72.73 floor.
    add_fx(
        &fixture.app,
        "USD",
        &[
            ("2025-01-02", "1.10"),
            ("2025-06-02", "1.20"),
            ("2026-01-02", "1.25"),
        ],
    )
    .await;
    add_prices(
        &fixture.app,
        fixture.nokia,
        "USD",
        &[
            ("2025-01-02", "100"),
            ("2025-06-02", "80"),
            ("2026-01-02", "120"),
        ],
    )
    .await;
    add_prices(
        &fixture.app,
        fixture.world,
        "USD",
        &[("2025-01-02", "100"), ("2026-01-02", "110")],
    )
    .await;
    store_outlook_in(
        &fixture,
        "USD",
        vec![stored_horizon(1, 0, "0", None, "0", (0.9, 0.4, 0.2))],
    )
    .await;

    let view = shown(&fixture).await;

    let score = &view["horizons"][0]["score"];
    assert_eq!(score["instrument_percent"], json!("5.6"), "{view}");
    assert_eq!(score["benchmark_percent"], json!("-3.2"), "{view}");
    assert_eq!(
        score["ai"],
        json!({ "positive": 0.01, "beats_benchmark": 0.36, "falls_20": 0.64 })
    );
}
