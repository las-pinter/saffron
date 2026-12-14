//! Alert pushes: an alert that fires reaches the local ntfy server and the inbox,
//! and a rule or a broken server decides what happens to the push.

mod common;

use std::sync::{Arc, Mutex, PoisonError};

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode, Uri},
    routing::post,
};
use common::{TestApp, book_steps, market_steps::add_prices, portfolio_steps::portfolio};
use saffron_core::instrument::InstrumentKind;
use serde_json::{Value, json};

/// One request the mock ntfy server received.
#[derive(Debug, Clone)]
struct Pushed {
    path: String,
    title: Option<String>,
    authorization: Option<String>,
    body: String,
}

/// A local stand-in for an ntfy server, recording what arrives.
async fn mock_ntfy() -> (String, Arc<Mutex<Vec<Pushed>>>) {
    let log: Arc<Mutex<Vec<Pushed>>> = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route("/{*topic}", post(record))
        .with_state(Arc::clone(&log));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind the mock");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{address}"), log)
}

async fn record(
    State(log): State<Arc<Mutex<Vec<Pushed>>>>,
    headers: HeaderMap,
    uri: Uri,
    body: String,
) -> StatusCode {
    let text = |name: &str| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    };
    log.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(Pushed {
            path: uri.path().to_owned(),
            title: text("title"),
            authorization: text("authorization"),
            body,
        });
    StatusCode::OK
}

fn pushed(log: &Arc<Mutex<Vec<Pushed>>>) -> Vec<Pushed> {
    log.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

struct Fixture {
    app: TestApp,
    cookie: String,
    portfolio: Value,
    stock: i64,
}

/// A portfolio with ten shares worth 60 each, and a price rule that breaches.
async fn fixture() -> Fixture {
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
    add_prices(
        &app,
        stock,
        "EUR",
        &[("2026-11-24", "55"), ("2026-11-25", "60")],
    )
    .await;
    // A one-stock portfolio is red on most risk figures; these tests count the
    // price rules' alerts and pushes only.
    sqlx::query("UPDATE alert_rules SET enabled = 0 WHERE kind = 'risk_level'")
        .execute(&app.state.pool)
        .await
        .expect("the risk-level rule");
    Fixture {
        app,
        cookie,
        portfolio,
        stock,
    }
}

impl Fixture {
    fn path(&self, tail: &str) -> String {
        format!("/api/portfolios/{}{tail}", self.portfolio)
    }

    async fn configure(&self, url: &str, topic: &str) -> Value {
        let reply = self
            .app
            .call(axum::http::Method::PATCH, "/api/settings")
            .cookie(&self.cookie)
            .json(json!({ "ntfy_url": url, "ntfy_topic": topic }))
            .send()
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        reply.json()
    }

    async fn rule(&self, body: Value) -> Value {
        let reply = self
            .app
            .post(&self.path("/alerts/rules"))
            .cookie(&self.cookie)
            .json(body)
            .send()
            .await;
        assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
        reply.json()
    }

    async fn run(&self) -> Vec<Value> {
        let reply = self
            .app
            .post(&self.path("/alerts/run"))
            .cookie(&self.cookie)
            .send()
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        reply.json().as_array().expect("alerts").clone()
    }

    async fn inbox(&self) -> Vec<Value> {
        let reply = self
            .app
            .get(&self.path("/alerts"))
            .cookie(&self.cookie)
            .send()
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        reply.json().as_array().expect("alerts").clone()
    }
}

#[tokio::test]
async fn an_alert_reaches_the_ntfy_server_and_the_inbox() {
    let f = fixture().await;
    let (url, log) = mock_ntfy().await;
    f.configure(&url, "saffron").await;
    f.rule(json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50", "grade": "act" }))
        .await;

    let fired = f.run().await;

    assert_eq!(fired.len(), 1);
    assert_eq!(f.inbox().await.len(), 1, "the inbox keeps the alert");
    let pushed = pushed(&log);
    assert_eq!(pushed.len(), 1, "the phone got one push");
    assert_eq!(pushed[0].path, "/saffron");
    assert_eq!(pushed[0].title.as_deref(), Some("Saffron: Price alert"));
    assert!(
        pushed[0].body.contains("Home: Nokia is 60 EUR, above 50"),
        "body: {}",
        pushed[0].body
    );
}

#[tokio::test]
async fn the_daily_pass_pushes_after_it_marks_the_day() {
    let f = fixture().await;
    let (url, log) = mock_ntfy().await;
    f.configure(&url, "saffron").await;
    f.rule(json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50", "grade": "act" }))
        .await;
    // 22:00 in Helsinki.
    f.app.advance(jiff::SignedDuration::from_hours(8));

    assert_eq!(
        saffron_server::alerts::tick(&f.app.state)
            .await
            .expect("the pass"),
        1
    );

    let mark = saffron_db::settings::get(&f.app.state.pool, saffron_server::alerts::LAST_RUN_KEY)
        .await
        .expect("settings");
    assert_eq!(mark.as_deref(), Some("2026-11-25"));
    assert_eq!(pushed(&log).len(), 1, "the daily pass pushes too");
}

#[tokio::test]
async fn a_price_rule_informs_by_default_and_reaches_only_the_inbox() {
    let f = fixture().await;
    let (url, log) = mock_ntfy().await;
    f.configure(&url, "saffron").await;
    let stored = f
        .rule(json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50" }))
        .await;
    assert_eq!(stored["grade"], json!("info"));
    assert_eq!(stored["lower_grade"], Value::Null);

    let fired = f.run().await;

    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0]["grade"], json!("info"));
    assert_eq!(f.inbox().await.len(), 1);
    assert_eq!(pushed(&log).len(), 0);
}

#[tokio::test]
async fn the_ntfy_token_is_sent_but_never_shown() {
    let f = fixture().await;
    let (url, log) = mock_ntfy().await;
    f.configure(&url, "saffron").await;
    let token = f
        .app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "ntfy_token": "tk_alerts_1" }))
        .send()
        .await;
    assert_eq!(token.status, StatusCode::OK, "{:?}", token.json());
    f.rule(json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50", "grade": "act" }))
        .await;

    f.run().await;

    let pushed = pushed(&log);
    assert_eq!(
        pushed[0].authorization.as_deref(),
        Some("Bearer tk_alerts_1")
    );
    let shown = f.app.get("/api/settings").cookie(&f.cookie).send().await;
    assert_eq!(shown.json()["ntfy"]["token_set"], json!(true));
    assert!(
        !shown.json().to_string().contains("tk_alerts_1"),
        "the token must not come back: {}",
        shown.json()
    );
}

#[tokio::test]
async fn lowering_a_rules_grade_from_act_silences_it() {
    let f = fixture().await;
    let (url, log) = mock_ntfy().await;
    f.configure(&url, "saffron").await;
    let stored = f
        .rule(json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50", "grade": "act" }))
        .await;
    assert_eq!(stored["grade"], json!("act"));
    let changed = f
        .app
        .call(
            axum::http::Method::PATCH,
            &f.path(&format!("/alerts/rules/{}", stored["id"])),
        )
        .cookie(&f.cookie)
        .json(json!({ "grade": "watch" }))
        .send()
        .await;
    assert_eq!(changed.status, StatusCode::OK, "{:?}", changed.json());
    assert_eq!(changed.json()["grade"], json!("watch"));

    let fired = f.run().await;

    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0]["grade"], json!("watch"));
    assert_eq!(f.inbox().await.len(), 1);
    assert_eq!(pushed(&log).len(), 0);
}

#[tokio::test]
async fn a_fourth_act_alert_in_a_day_stays_in_the_inbox() {
    let f = fixture().await;
    let (url, log) = mock_ntfy().await;
    f.configure(&url, "saffron").await;
    for threshold in ["10", "20", "30", "40"] {
        f.rule(json!({
            "kind": "price_above", "instrument_id": f.stock, "threshold": threshold,
            "grade": "act",
        }))
        .await;
    }

    // 22:00 in Helsinki: the daily pass fires all four.
    f.app.advance(jiff::SignedDuration::from_hours(8));
    let tick = saffron_server::alerts::tick;
    assert_eq!(tick(&f.app.state).await.expect("the pass"), 4);

    assert_eq!(f.inbox().await.len(), 4, "every alert is in the inbox");
    assert_eq!(pushed(&log).len(), 3, "three act pushes a day at most");

    // The next local day opens three new slots, and the cooldown has passed.
    f.app.advance(jiff::SignedDuration::from_hours(24));
    assert_eq!(tick(&f.app.state).await.expect("the next pass"), 4);
    assert_eq!(pushed(&log).len(), 6);
}

#[tokio::test]
async fn an_unconfigured_push_spends_no_slot() {
    let f = fixture().await;
    for threshold in ["10", "20", "30"] {
        f.rule(json!({
            "kind": "price_above", "instrument_id": f.stock, "threshold": threshold,
            "grade": "act",
        }))
        .await;
    }
    assert_eq!(f.run().await.len(), 3);

    let pushed_at: i64 =
        sqlx::query_scalar("SELECT count(*) FROM alerts WHERE pushed_at IS NOT NULL")
            .fetch_one(&f.app.state.pool)
            .await
            .expect("the pushed count");
    assert_eq!(pushed_at, 0);
}

#[tokio::test]
async fn only_a_news_rule_takes_a_lower_grade() {
    let f = fixture().await;
    let reply = f
        .app
        .post(&f.path("/alerts/rules"))
        .cookie(&f.cookie)
        .json(json!({
            "kind": "price_above", "instrument_id": f.stock, "threshold": "50",
            "lower_grade": "info",
        }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{:?}", reply.json());
    assert_eq!(reply.json()["error"], json!("lower_grade_not_allowed"));

    let news = f
        .rule(json!({ "kind": "news_impact", "threshold": "4", "lower_grade": "info" }))
        .await;
    assert_eq!(news["grade"], json!("act"));
    assert_eq!(news["lower_grade"], json!("info"));
}

#[tokio::test]
async fn a_stored_token_can_be_cleared() {
    let f = fixture().await;
    f.app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "ntfy_token": "tk_alerts_1" }))
        .send()
        .await;

    let cleared = f
        .app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "ntfy_token": "" }))
        .send()
        .await;

    assert_eq!(cleared.status, StatusCode::OK, "{:?}", cleared.json());
    assert_eq!(cleared.json()["ntfy"]["token_set"], json!(false));
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM settings WHERE key = 'ntfy.token'")
        .fetch_one(&f.app.state.pool)
        .await
        .expect("the settings row");
    assert_eq!(rows, 0);
}

#[tokio::test]
async fn the_ntfy_token_is_sealed_in_the_database() {
    let f = fixture().await;
    f.app
        .call(axum::http::Method::PATCH, "/api/settings")
        .cookie(&f.cookie)
        .json(json!({ "ntfy_token": "tk_alerts_1" }))
        .send()
        .await;

    let stored: String = sqlx::query_scalar("SELECT value FROM settings WHERE key = 'ntfy.token'")
        .fetch_one(&f.app.state.pool)
        .await
        .expect("the sealed token");

    assert!(stored.starts_with("v1:"), "sealed text: {stored}");
    assert!(!stored.contains("tk_alerts_1"));
}

#[tokio::test]
async fn a_sealed_token_is_found_when_no_user_has_a_second_factor() {
    let f = fixture().await;
    sqlx::query("INSERT INTO settings (key, value) VALUES ('ntfy.token', 'v1:sealed')")
        .execute(&f.app.state.pool)
        .await
        .expect("store a sealed token");

    let found = saffron_server::secrets::stored_secret(&f.app.state.pool)
        .await
        .expect("the probe");

    assert_eq!(
        found,
        Some(("v1:sealed".to_owned(), "ntfy.token".to_owned()))
    );
}

#[tokio::test]
async fn a_users_two_factor_seed_wins_the_key_probe() {
    let f = fixture().await;
    sqlx::query("INSERT INTO settings (key, value) VALUES ('ntfy.token', 'v1:token')")
        .execute(&f.app.state.pool)
        .await
        .expect("store a sealed token");
    let user: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, display_name, created_at, totp_pending)
         VALUES ('owner', 'Owner', '2026-11-25T12:00:00Z', 'v1:totp') RETURNING id",
    )
    .fetch_one(&f.app.state.pool)
    .await
    .expect("store a seed");

    let found = saffron_server::secrets::stored_secret(&f.app.state.pool)
        .await
        .expect("the probe");

    assert_eq!(found, Some(("v1:totp".to_owned(), format!("totp:{user}"))));
}

#[tokio::test]
async fn a_test_notification_reaches_the_server_and_is_audited() {
    let f = fixture().await;
    let (url, log) = mock_ntfy().await;
    f.configure(&url, "saffron").await;

    let reply = f
        .app
        .post("/api/settings/ntfy/test")
        .cookie(&f.cookie)
        .send()
        .await;

    assert_eq!(reply.status, StatusCode::NO_CONTENT, "{:?}", reply.json());
    let pushed = pushed(&log);
    assert_eq!(pushed.len(), 1);
    assert_eq!(
        pushed[0].title.as_deref(),
        Some("Saffron test notification")
    );
    let audits: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'settings.ntfy_test'")
            .fetch_one(&f.app.state.pool)
            .await
            .expect("audit log");
    assert_eq!(audits, 1);
}

#[tokio::test]
async fn a_regular_user_cannot_send_a_test_notification() {
    let f = fixture().await;
    let (url, log) = mock_ntfy().await;
    f.configure(&url, "saffron").await;
    f.app.create_user(&f.cookie, "member").await;
    let member = common::portfolio_steps::sign_in(&f.app, "member").await;

    let reply = f
        .app
        .post("/api/settings/ntfy/test")
        .cookie(&member)
        .send()
        .await;

    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{:?}", reply.json());
    assert_eq!(pushed(&log).len(), 0, "nothing reached the server");
}

#[tokio::test]
async fn a_base_path_and_a_subtopic_reach_the_same_path() {
    let f = fixture().await;
    let (url, log) = mock_ntfy().await;
    // The URL's path is a prefix; the topic keeps its subtopic.
    f.configure(&format!("{url}/ntfy"), "alerts/phone").await;
    f.rule(json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50", "grade": "act" }))
        .await;

    f.run().await;

    let pushed = pushed(&log);
    assert_eq!(pushed.len(), 1);
    assert_eq!(pushed[0].path, "/ntfy/alerts/phone");
}

#[tokio::test]
async fn a_test_notification_needs_a_configuration() {
    let f = fixture().await;

    let reply = f
        .app
        .post("/api/settings/ntfy/test")
        .cookie(&f.cookie)
        .send()
        .await;

    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{:?}", reply.json());
    assert_eq!(reply.json()["error"], json!("notify_not_configured"));
}

#[tokio::test]
async fn a_failed_push_keeps_the_inbox_alert() {
    let f = fixture().await;
    // Nothing listens there.
    f.configure("http://127.0.0.1:1", "saffron").await;
    f.rule(json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50", "grade": "act" }))
        .await;

    let fired = f.run().await;

    assert_eq!(fired.len(), 1, "the pass still succeeds");
    assert_eq!(f.inbox().await.len(), 1, "the alert is in the inbox");
}

#[tokio::test]
async fn a_bad_url_or_topic_is_refused() {
    let f = fixture().await;
    let invalid = [
        (json!({ "ntfy_url": "ftp://ntfy.sh" }), "invalid_url"),
        (json!({ "ntfy_url": "ntfy.sh/topic" }), "invalid_url"),
        (json!({ "ntfy_topic": "a b" }), "invalid_topic"),
        (json!({ "ntfy_topic": "a//b" }), "invalid_topic"),
    ];
    for (body, code) in invalid {
        let reply = f
            .app
            .call(axum::http::Method::PATCH, "/api/settings")
            .cookie(&f.cookie)
            .json(body.clone())
            .send()
            .await;
        assert_eq!(
            reply.status,
            StatusCode::BAD_REQUEST,
            "{body}: {:?}",
            reply.json()
        );
        assert_eq!(reply.json()["error"], json!(code), "{body}");
    }

    // A cleared URL turns pushes off again.
    f.configure("http://ntfy.sh", "saffron").await;
    let cleared = f.configure("", "saffron").await;
    assert_eq!(cleared["ntfy"]["ready"], json!(false));
}
