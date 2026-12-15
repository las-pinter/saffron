//! The formula routes: CRUD validation, read values, preview, permissions, the
//! cascades, and the audit trail.

mod common;

use axum::http::{Method, StatusCode};
use common::{
    Reply, TestApp, book_steps,
    market_steps::add_prices,
    portfolio_steps::{Household, household, portfolio, share},
};
use saffron_core::instrument::InstrumentKind;
use saffron_db::formulas::{self, NewFormula};
use serde_json::{Value, json};

struct Fixture {
    app: TestApp,
    admin: String,
    portfolio: Value,
    account: i64,
    stock: i64,
}

/// A portfolio holding one stock, and a member who is its editor.
async fn fixture() -> Fixture {
    let Household { app, admin, .. } = household().await;
    let portfolio = portfolio(&app, &admin, "Home").await;
    share(&app, &admin, &portfolio, "member", "editor").await;
    let account = book_steps::account(
        &app,
        &admin,
        &portfolio,
        json!({ "name": "Book", "kind": "book_entry" }),
    )
    .await;
    let stock = book_steps::instrument(&app, "Nokia", InstrumentKind::Stock, "EUR").await;
    book_steps::record(
        &app,
        &admin,
        &portfolio,
        book_steps::deposit(account, "2025-11-20", "1000"),
    )
    .await;
    book_steps::record(
        &app,
        &admin,
        &portfolio,
        json!({
            "account_id": account, "instrument_id": stock, "kind": "buy",
            "date": "2025-12-01", "quantity": "10", "price": "10",
        }),
    )
    .await;
    add_prices(
        &app,
        stock,
        "EUR",
        &[("2025-12-01", "10"), ("2026-10-01", "20")],
    )
    .await;
    Fixture {
        app,
        admin,
        portfolio,
        account,
        stock,
    }
}

fn base(fixture: &Fixture) -> String {
    format!(
        "/api/portfolios/{}/formulas",
        fixture.portfolio.as_i64().expect("portfolio id")
    )
}

fn formula(body: Value) -> Value {
    let mut body = body;
    body["scope"] = body
        .get("scope")
        .cloned()
        .unwrap_or_else(|| json!("portfolio"));
    body["expression"] = body
        .get("expression")
        .cloned()
        .unwrap_or_else(|| json!("portfolio.holdings_count"));
    body
}

async fn create(fixture: &Fixture, body: Value) -> Reply {
    fixture
        .app
        .post(&base(fixture))
        .cookie(&fixture.admin)
        .json(formula(body))
        .send()
        .await
}

async fn patch(fixture: &Fixture, id: &Value, body: Value) -> Reply {
    fixture
        .app
        .call(Method::PATCH, &format!("{}/{id}", base(fixture)))
        .cookie(&fixture.admin)
        .json(body)
        .send()
        .await
}

#[tokio::test]
async fn an_editor_creates_reads_changes_and_deletes_a_formula() {
    let f = fixture().await;
    let created = create(
        &f,
        json!({
            "name": "  Drift watch  ",
            "expression": "portfolio.holdings_count",
            "description": "How many instruments are held.",
            "format": "percent",
        }),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    let created = created.json();
    assert_eq!(created["name"], json!("Drift watch"), "the name is trimmed");
    assert_eq!(created["scope"], json!("portfolio"));
    assert_eq!(created["format"], json!("percent"));
    assert_eq!(created["show_as_metric"], json!(true));
    assert_eq!(created["alert"], Value::Null);
    assert_eq!(created["values"][0]["kind"], json!("number"));
    assert_eq!(created["values"][0]["text"], json!("1"));
    let id = created["id"].clone();

    let listed = f.app.get(&base(&f)).cookie(&f.admin).send().await;
    assert_eq!(listed.status, StatusCode::OK, "{:?}", listed.json());
    assert_eq!(listed.json(), json!([created]));

    // The editor creates the rule on the first enable, not before.
    let changed = patch(
        &f,
        &id,
        json!({ "name": "Drift", "show_as_metric": false, "alert": { "enabled": true } }),
    )
    .await;
    assert_eq!(changed.status, StatusCode::OK, "{:?}", changed.json());
    let changed = changed.json();
    assert_eq!(changed["name"], json!("Drift"));
    assert_eq!(changed["show_as_metric"], json!(false));
    assert_eq!(changed["alert"]["enabled"], json!(true));
    assert_eq!(changed["alert"]["grade"], json!("info"));

    let deleted = f
        .app
        .call(Method::DELETE, &format!("{}/{id}", base(&f)))
        .cookie(&f.admin)
        .send()
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let listed = f.app.get(&base(&f)).cookie(&f.admin).send().await;
    assert_eq!(listed.json(), json!([]));
    let rules: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM alert_rules WHERE portfolio_id = ? AND kind = 'formula'",
    )
    .bind(f.portfolio.as_i64().expect("portfolio id"))
    .fetch_one(&f.app.state.pool)
    .await
    .expect("rules");
    assert_eq!(rules, 0, "the rule goes with its formula");
}

#[tokio::test]
async fn a_duplicate_name_is_a_conflict() {
    let f = fixture().await;
    assert_eq!(
        create(&f, json!({ "name": "Same" })).await.status,
        StatusCode::CREATED
    );
    let duplicate = create(&f, json!({ "name": " Same " })).await;
    assert_eq!(
        duplicate.status,
        StatusCode::CONFLICT,
        "{:?}",
        duplicate.json()
    );
    assert_eq!(duplicate.json()["error"], json!("duplicate_name"));

    // Another portfolio may use the same name.
    let other = portfolio(&f.app, &f.admin, "Other").await;
    let reply = f
        .app
        .post(&format!("/api/portfolios/{other}/formulas"))
        .cookie(&f.admin)
        .json(json!({ "name": "Same", "scope": "portfolio", "expression": "1" }))
        .send()
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
}

#[tokio::test]
async fn a_viewer_reads_formulas_but_may_not_write_them() {
    let Household { app, admin, member } = household().await;
    let portfolio = portfolio(&app, &admin, "Home").await;
    share(&app, &admin, &portfolio, "member", "viewer").await;
    let path = format!("/api/portfolios/{portfolio}/formulas");
    let created = app
        .post(&path)
        .cookie(&admin)
        .json(json!({ "name": "Read me", "scope": "portfolio", "expression": "1" }))
        .send()
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    let id = created.json()["id"].clone();

    let read = app.get(&path).cookie(&member).send().await;
    assert_eq!(read.status, StatusCode::OK, "{:?}", read.json());
    assert_eq!(read.json().as_array().expect("a list").len(), 1);

    let write = app
        .post(&path)
        .cookie(&member)
        .json(json!({ "name": "No", "scope": "portfolio", "expression": "1" }))
        .send()
        .await;
    assert_eq!(write.status, StatusCode::FORBIDDEN, "{:?}", write.json());
    let changed = app
        .call(Method::PATCH, &format!("{path}/{id}"))
        .cookie(&member)
        .json(json!({ "name": "No" }))
        .send()
        .await;
    assert_eq!(
        changed.status,
        StatusCode::FORBIDDEN,
        "{:?}",
        changed.json()
    );
    let deleted = app
        .call(Method::DELETE, &format!("{path}/{id}"))
        .cookie(&member)
        .send()
        .await;
    assert_eq!(deleted.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn the_schema_reference_follows_each_scope() {
    let Household { app, admin, member } = household().await;
    let portfolio = portfolio(&app, &admin, "Home").await;
    share(&app, &admin, &portfolio, "member", "viewer").await;
    let path = format!("/api/portfolios/{portfolio}/formulas/schema");

    let reply = app.get(&path).cookie(&member).send().await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let schema = reply.json();
    let fields = |scope: &str| {
        schema[scope]["fields"]
            .as_array()
            .expect("a field list")
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
    };
    let functions = |scope: &str| {
        schema[scope]["functions"]
            .as_array()
            .expect("a function list")
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
    };

    assert!(fields("portfolio").contains(&"portfolio.total_value"));
    assert!(!fields("portfolio").contains(&"holding.quantity"));
    assert!(fields("holding").contains(&"holding.quantity"));
    assert!(functions("holding").contains(&"round(number, places)"));
    assert!(!functions("holding").contains(&"portfolio.max_weight()"));
}

#[tokio::test]
async fn formula_requests_are_validated() {
    let f = fixture().await;
    let long_name = "n".repeat(81);
    let long_description = "d".repeat(501);
    let bad = [
        (json!({ "name": "   " }), "invalid_name"),
        (json!({ "name": long_name }), "invalid_name"),
        (
            json!({ "name": "Long", "description": long_description }),
            "invalid_description",
        ),
        (
            json!({ "name": "Unknown", "expression": "portfolio.nope > 1" }),
            "unknown_field",
        ),
        (
            json!({ "name": "Broken", "expression": "1 +" }),
            "invalid_expression",
        ),
        (
            json!({ "name": "Wrong scope", "expression": "holding.quantity > 1" }),
            "unknown_field",
        ),
        (
            json!({ "name": "Off", "show_as_metric": false, "alert": { "enabled": false } }),
            "nothing_enabled",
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

    let created = create(&f, json!({ "name": "Fine" })).await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    let id = created.json()["id"].clone();
    let empty = patch(&f, &id, json!({})).await;
    assert_eq!(empty.status, StatusCode::BAD_REQUEST);
    assert_eq!(empty.json()["error"], json!("empty_update"));
    let wrong = patch(&f, &id, json!({ "expression": "portfolio.nope" })).await;
    assert_eq!(wrong.status, StatusCode::BAD_REQUEST);
    assert_eq!(wrong.json()["error"], json!("unknown_field"));
    let off = patch(&f, &id, json!({ "show_as_metric": false })).await;
    assert_eq!(off.status, StatusCode::BAD_REQUEST);
    assert_eq!(off.json()["error"], json!("nothing_enabled"));
}

#[tokio::test]
async fn a_formula_limit_is_refused() {
    let f = fixture().await;
    let portfolio_id = f.portfolio.as_i64().expect("portfolio id");
    for index in 0..50 {
        let name = format!("Formula {index}");
        let new = NewFormula {
            portfolio_id,
            created_by: None,
            name: &name,
            scope: "portfolio",
            expression: "1",
            description: "",
            format: "number",
            show_as_metric: true,
            alert: None,
        };
        formulas::create(&f.app.state.pool, &new, "2026-11-25T12:00:00Z")
            .await
            .expect("a stored formula");
    }
    let reply = create(&f, json!({ "name": "One more" })).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{:?}", reply.json());
    assert_eq!(reply.json()["error"], json!("formula_limit"));
}

#[tokio::test]
async fn deleting_a_formula_cascades_its_alert_rule_and_alerts() {
    let f = fixture().await;
    let created = create(
        &f,
        json!({
            "name": "Alert me",
            "expression": "portfolio.total_value > 0",
            "alert": { "enabled": true, "grade": "act" },
        }),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    let created = created.json();
    // A sell template asks for `act`, and the rule keeps the grade it asked for.
    assert_eq!(created["alert"]["grade"], json!("act"));
    let id = created["id"].clone();
    let rule = created["alert"]["rule_id"].as_i64().expect("the rule id");
    sqlx::query(
        "INSERT INTO alerts (rule_id, portfolio_id, value, detail, fired_at)
         VALUES (?, ?, '1', 'Alert me', '2026-11-25T12:00:00Z')",
    )
    .bind(rule)
    .bind(f.portfolio.as_i64().expect("portfolio id"))
    .execute(&f.app.state.pool)
    .await
    .expect("an alert");

    let deleted = f
        .app
        .call(Method::DELETE, &format!("{}/{id}", base(&f)))
        .cookie(&f.admin)
        .send()
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let rules: i64 = sqlx::query_scalar("SELECT count(*) FROM alert_rules WHERE id = ?")
        .bind(rule)
        .fetch_one(&f.app.state.pool)
        .await
        .expect("rules");
    assert_eq!(rules, 0, "the rule cascades from its formula");
    let alerts: i64 = sqlx::query_scalar("SELECT count(*) FROM alerts WHERE rule_id = ?")
        .bind(rule)
        .fetch_one(&f.app.state.pool)
        .await
        .expect("alerts");
    assert_eq!(alerts, 0, "the alerts cascade from the rule");
}

#[tokio::test]
async fn formula_changes_are_audited() {
    let f = fixture().await;
    let created = create(
        &f,
        json!({
            "name": "Audited",
            "expression": "portfolio.total_value > 0",
            "alert": { "enabled": true },
        }),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    let id = created.json()["id"].clone();
    patch(
        &f,
        &id,
        json!({ "alert": { "enabled": true, "grade": "watch" } }),
    )
    .await;
    patch(&f, &id, json!({ "description": "Changed" })).await;
    f.app
        .call(Method::DELETE, &format!("{}/{id}", base(&f)))
        .cookie(&f.admin)
        .send()
        .await;

    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_log
         WHERE action LIKE 'formula.%' OR action LIKE 'alert.rule_%'
         ORDER BY id",
    )
    .fetch_all(&f.app.state.pool)
    .await
    .expect("audit");
    assert_eq!(
        actions,
        [
            "formula.create",
            "alert.rule_create",
            "formula.update",
            "alert.rule_update",
            "formula.update",
            "formula.delete",
            "alert.rule_delete",
        ]
    );
}

#[tokio::test]
async fn the_typed_rule_routes_do_not_manage_a_formula_rule() {
    let f = fixture().await;
    let created = create(
        &f,
        json!({
            "name": "Not typed",
            "expression": "portfolio.total_value > 0",
            "alert": { "enabled": true },
        }),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    let rule = created.json()["alert"]["rule_id"].clone();
    let path = format!("/api/portfolios/{}/alerts/rules", f.portfolio);
    let listed = f.app.get(&path).cookie(&f.admin).send().await;
    let typed = listed
        .json()
        .as_array()
        .expect("a list")
        .iter()
        .filter(|rule| rule["kind"] == json!("formula"))
        .count();
    assert_eq!(typed, 0, "the typed list hides it");
    let changed = f
        .app
        .call(Method::PATCH, &format!("{path}/{rule}"))
        .cookie(&f.admin)
        .json(json!({ "enabled": false }))
        .send()
        .await;
    assert_eq!(changed.status, StatusCode::BAD_REQUEST);
    assert_eq!(changed.json()["error"], json!("formula_rule_managed"));
    let deleted = f
        .app
        .call(Method::DELETE, &format!("{path}/{rule}"))
        .cookie(&f.admin)
        .send()
        .await;
    assert_eq!(deleted.status, StatusCode::BAD_REQUEST);
    assert_eq!(deleted.json()["error"], json!("formula_rule_managed"));
    let made = f
        .app
        .post(&path)
        .cookie(&f.admin)
        .json(json!({ "kind": "formula" }))
        .send()
        .await;
    assert_eq!(made.status, StatusCode::BAD_REQUEST);
    assert_eq!(made.json()["error"], json!("formula_rule_managed"));
}

#[tokio::test]
async fn preview_reads_a_value_or_its_reason() {
    let f = fixture().await;
    let path = format!("{}/preview", base(&f));
    let value = f
        .app
        .post(&path)
        .cookie(&f.admin)
        .json(json!({ "scope": "portfolio", "expression": "portfolio.holdings_count" }))
        .send()
        .await;
    assert_eq!(value.status, StatusCode::OK, "{:?}", value.json());
    assert_eq!(value.json()["values"][0]["kind"], json!("number"));
    assert_eq!(value.json()["values"][0]["text"], json!("1"));

    let reason = f
        .app
        .post(&path)
        .cookie(&f.admin)
        .json(json!({ "scope": "portfolio", "expression": "1 / 0" }))
        .send()
        .await;
    assert_eq!(reason.status, StatusCode::OK, "{:?}", reason.json());
    assert_eq!(
        reason.json()["values"][0]["unavailable"],
        json!("the formula divides by zero")
    );

    let missing_instrument = f
        .app
        .post(&path)
        .cookie(&f.admin)
        .json(json!({ "scope": "holding", "expression": "holding.quantity" }))
        .send()
        .await;
    assert_eq!(missing_instrument.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        missing_instrument.json()["error"],
        json!("instrument_required")
    );

    let holding = f
        .app
        .post(&path)
        .cookie(&f.admin)
        .json(json!({
            "scope": "holding", "expression": "holding.quantity",
            "instrument_id": f.stock,
        }))
        .send()
        .await;
    assert_eq!(holding.status, StatusCode::OK, "{:?}", holding.json());
    let values = holding.json()["values"].as_array().expect("values").clone();
    assert_eq!(values.len(), 1);
    assert_eq!(values[0]["account_id"], json!(f.account));
    assert_eq!(values[0]["kind"], json!("number"));
    assert_eq!(values[0]["text"], json!("10"));
}

#[tokio::test]
async fn formula_values_are_computed_on_read() {
    let f = fixture().await;
    let portfolio_formula = create(
        &f,
        json!({ "name": "Count", "expression": "portfolio.holdings_count" }),
    )
    .await;
    assert_eq!(
        portfolio_formula.status,
        StatusCode::CREATED,
        "{:?}",
        portfolio_formula.json()
    );
    let holding_formula = create(
        &f,
        json!({
            "name": "Units",
            "scope": "holding",
            "expression": "holding.quantity",
        }),
    )
    .await;
    assert_eq!(
        holding_formula.status,
        StatusCode::CREATED,
        "{:?}",
        holding_formula.json()
    );
    let holding_id = holding_formula.json()["id"].clone();

    // Without an instrument, a holding formula has no positions to read.
    let listed = f.app.get(&base(&f)).cookie(&f.admin).send().await;
    assert_eq!(listed.status, StatusCode::OK, "{:?}", listed.json());
    let listed = listed.json();
    let count = listed
        .as_array()
        .expect("a list")
        .iter()
        .find(|formula| formula["name"] == json!("Count"))
        .expect("the portfolio formula");
    assert_eq!(count["values"][0]["text"], json!("1"));
    let units = listed
        .as_array()
        .expect("a list")
        .iter()
        .find(|formula| formula["id"] == holding_id)
        .expect("the holding formula");
    assert_eq!(units["values"], json!([]));

    // With the instrument, it reads each position that holds it.
    let listed = f
        .app
        .get(&format!("{}?instrument_id={}", base(&f), f.stock))
        .cookie(&f.admin)
        .send()
        .await;
    assert_eq!(listed.status, StatusCode::OK, "{:?}", listed.json());
    let listed = listed.json();
    let units = listed
        .as_array()
        .expect("a list")
        .iter()
        .find(|formula| formula["id"] == holding_id)
        .expect("the holding formula");
    let values = units["values"].as_array().expect("values");
    assert_eq!(values.len(), 1);
    assert_eq!(values[0]["account_id"], json!(f.account));
    assert_eq!(values[0]["text"], json!("10"));
}

#[tokio::test]
async fn a_formula_keeps_at_least_one_use() {
    let f = fixture().await;
    let alert_only = create(
        &f,
        json!({
            "name": "Alert only",
            "expression": "portfolio.total_value > 0",
            "show_as_metric": false,
            "alert": { "enabled": true },
        }),
    )
    .await;
    assert_eq!(
        alert_only.status,
        StatusCode::CREATED,
        "{:?}",
        alert_only.json()
    );
    let id = alert_only.json()["id"].clone();
    let off = patch(&f, &id, json!({ "alert": { "enabled": false } })).await;
    assert_eq!(off.status, StatusCode::BAD_REQUEST, "{:?}", off.json());
    assert_eq!(off.json()["error"], json!("nothing_enabled"));
}

#[tokio::test]
async fn a_partial_alert_change_keeps_the_enabled_state() {
    let f = fixture().await;
    let created = create(
        &f,
        json!({
            "name": "Armed",
            "expression": "portfolio.total_value > 0",
            "alert": { "enabled": true },
        }),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    let id = created.json()["id"].clone();

    let disabled = patch(&f, &id, json!({ "alert": { "enabled": false } })).await;
    assert_eq!(disabled.status, StatusCode::OK, "{:?}", disabled.json());
    assert_eq!(disabled.json()["alert"]["enabled"], json!(false));

    // Changing only the grade, or sending an empty alert object, must not
    // re-arm a rule the editor turned off.
    for body in [
        json!({ "alert": { "grade": "act" } }),
        json!({ "alert": {} }),
    ] {
        let changed = patch(&f, &id, body.clone()).await;
        assert_eq!(
            changed.status,
            StatusCode::OK,
            "{body}: {:?}",
            changed.json()
        );
        assert_eq!(changed.json()["alert"]["enabled"], json!(false), "{body}");
    }

    // A formula without a rule is not given one by a partial alert object.
    let metric_only = create(&f, json!({ "name": "No rule yet" })).await;
    assert_eq!(
        metric_only.status,
        StatusCode::CREATED,
        "{:?}",
        metric_only.json()
    );
    let metric_id = metric_only.json()["id"].clone();
    for body in [
        json!({ "alert": {} }),
        json!({ "alert": { "grade": "watch" } }),
    ] {
        let changed = patch(&f, &metric_id, body.clone()).await;
        assert_eq!(
            changed.status,
            StatusCode::OK,
            "{body}: {:?}",
            changed.json()
        );
        assert_eq!(changed.json()["alert"], Value::Null, "{body}");
    }
    let rules: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM alert_rules WHERE portfolio_id = ? AND formula_id = ?",
    )
    .bind(f.portfolio.as_i64().expect("portfolio id"))
    .bind(metric_id.as_i64().expect("formula id"))
    .fetch_one(&f.app.state.pool)
    .await
    .expect("rules");
    assert_eq!(rules, 0, "a partial alert object creates no rule");
}

#[tokio::test]
async fn another_portfolios_formula_is_not_found() {
    let f = fixture().await;
    let created = create(&f, json!({ "name": "Mine" })).await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    let id = created.json()["id"].clone();
    let other = portfolio(&f.app, &f.admin, "Other").await;
    let path = format!("/api/portfolios/{other}/formulas/{id}");

    let changed = f
        .app
        .call(Method::PATCH, &path)
        .cookie(&f.admin)
        .json(json!({ "name": "Stolen" }))
        .send()
        .await;
    assert_eq!(
        changed.status,
        StatusCode::NOT_FOUND,
        "{:?}",
        changed.json()
    );
    let deleted = f
        .app
        .call(Method::DELETE, &path)
        .cookie(&f.admin)
        .send()
        .await;
    assert_eq!(deleted.status, StatusCode::NOT_FOUND);

    let listed = f.app.get(&base(&f)).cookie(&f.admin).send().await;
    assert_eq!(listed.json()[0]["name"], json!("Mine"));
}
