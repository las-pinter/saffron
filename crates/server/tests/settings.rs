//! The installation settings, and the FT fallback they switch on.

mod common;

use axum::http::{Method, StatusCode};
use common::instrument_steps::{Market, add, market};
use jiff::SignedDuration;
use saffron_server::refresh;
use serde_json::json;

#[allow(dead_code)]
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
async fn op_fund_data_is_on_until_an_administrator_turns_it_off() {
    let market = market().await;
    let default = market
        .app
        .get("/api/settings")
        .cookie(&market.admin)
        .send()
        .await;

    assert_eq!(default.json()["op_funds"], json!(true));

    let off = market
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&market.admin)
        .json(json!({ "op_funds": false }))
        .send()
        .await;
    let shown = market
        .app
        .get("/api/settings")
        .cookie(&market.admin)
        .send()
        .await;

    assert_eq!(
        (off.status, shown.json()["op_funds"].clone()),
        (StatusCode::OK, json!(false))
    );
}

#[tokio::test]
async fn a_fallback_price_needs_the_setting_and_an_administrator() {
    let market = market().await;
    market.app.create_user(&market.admin, "member").await;
    let member = common::instrument_steps::member_cookie(&market).await;

    let refused = market
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&member)
        .json(json!({ "ft_fallback": true }))
        .send()
        .await;
    let shown = market
        .app
        .get("/api/settings")
        .cookie(&market.admin)
        .send()
        .await;
    let member_shown = market.app.get("/api/settings").cookie(&member).send().await;

    assert_eq!(member_shown.status, StatusCode::FORBIDDEN);
    // The AI block is built apart: one json! literal this deep overruns the
    // macro's recursion limit.
    let ai = json!({
                    "provider": "anthropic",
                    "anthropic_model": "claude-sonnet-5-5",
                    "anthropic_base": "https://api.anthropic.com",
                    "anthropic_key_set": false,
                    "openai_base": "https://api.openai.com/v1",
                    "openai_model": "",
                    "openai_key_set": false,
                    "opencode_base": "https://opencode.ai/inference/go/openai/v1",
                    "opencode_model": "",
                    "opencode_key_set": false,
                    "exa_key_set": false,
                    "exa_base": "https://api.exa.ai",
                    "scheduled_search": false,
                    "search_price_eur": "0.005",
                    "search_price_default": "0.005",
                    "search_price_max": "1",
                    "cap_eur": "10",
                    "prices": "",
                    "reply_budget_digest": "",
                    "reply_budget_call": "",
                    "reply_budget_news": "",
                    "reply_budget_ask": "",
                    "reply_budget_discovery": "",
                    "reply_budget_formula": "",
                    "reply_budget_outlook": "",
                    "reply_budget_scan": "",
                    "reply_budget_review": "",
                    "reply_budget_defaults": {
                        "digest": 2000,
                        "call": 1200,
                        "news": 1000,
                        "ask": 2000,
                        "discovery": 2000,
                        "formula": 800,
                        "outlook": 1500,
                        "scan": 2000,
                        "review": 800,
                    },
                    "reply_budget_max": 8000,
    });
    assert_eq!(
        (refused.status, shown.json()),
        (
            StatusCode::FORBIDDEN,
            json!({
                "ft_fallback": false,
                "op_funds": true,
                "digest_on": false,
                "discovery_on": false,
                "review_on": false,
                "ntfy": { "url": "", "topic": "", "token_set": false, "ready": false },
                "news": { "nasdaq": true, "google": true },
                "ai": ai,
            })
        )
    );
}

#[tokio::test]
async fn without_the_setting_the_fallback_stays_off() {
    let market = market().await;
    let id = op_fund(&market).await;
    // Funds are due after 20:00 Helsinki; the clock starts at 14:00.
    market.app.advance(SignedDuration::from_hours(6));
    market
        .yahoo
        .fail_yahoo_with(StatusCode::INTERNAL_SERVER_ERROR);

    refresh::tick(&market.app.state).await.expect("refresh");

    assert_eq!(latest(&market, id).await, json!(null));
}

#[tokio::test]
async fn the_ai_provider_is_stored_and_its_key_is_sealed() {
    let market = market().await;

    let saved = market
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&market.admin)
        .json(json!({
            "ai_provider": "openai",
            "ai_anthropic_model": "claude-opus-5-5",
            "ai_anthropic_key": "sk-ant-secret",
            "ai_openai_base": "http://127.0.0.1:11434/v1",
            "ai_openai_model": "llama3",
            "ai_cap_eur": "2.5",
        }))
        .send()
        .await;

    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    let ai = &saved.json()["ai"];
    assert_eq!(ai["provider"], json!("openai"));
    assert_eq!(ai["anthropic_model"], json!("claude-opus-5-5"));
    assert_eq!(ai["anthropic_key_set"], json!(true));
    assert_eq!(ai["openai_base"], json!("http://127.0.0.1:11434/v1"));
    assert_eq!(ai["openai_model"], json!("llama3"));
    assert_eq!(ai["cap_eur"], json!("2.5"));
    assert!(
        ai.get("anthropic_key").is_none(),
        "the key never comes back"
    );
    let stored: String = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
        .bind("ai.anthropic_key")
        .fetch_one(&market.app.state.pool)
        .await
        .expect("the sealed key");
    assert_ne!(stored, "sk-ant-secret");
}

#[tokio::test]
async fn the_opencode_go_settings_are_stored_and_its_key_is_sealed() {
    let market = market().await;

    let saved = market
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&market.admin)
        .json(json!({
            "ai_provider": "opencode-go",
            "ai_opencode_base": "http://127.0.0.1:11434/openai/v1",
            "ai_opencode_model": "a-go-model",
            "ai_opencode_key": "go-secret",
        }))
        .send()
        .await;

    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    let ai = &saved.json()["ai"];
    assert_eq!(ai["provider"], json!("opencode-go"));
    assert_eq!(
        ai["opencode_base"],
        json!("http://127.0.0.1:11434/openai/v1")
    );
    assert_eq!(ai["opencode_model"], json!("a-go-model"));
    assert_eq!(ai["opencode_key_set"], json!(true));
    assert!(ai.get("opencode_key").is_none(), "the key never comes back");
    let stored: String = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
        .bind("ai.opencode_key")
        .fetch_one(&market.app.state.pool)
        .await
        .expect("the sealed key");
    assert_ne!(stored, "go-secret");

    let cleared = market
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&market.admin)
        .json(json!({ "ai_opencode_key": "" }))
        .send()
        .await;
    assert_eq!(cleared.status, StatusCode::OK, "{:?}", cleared.json());
    assert_eq!(cleared.json()["ai"]["opencode_key_set"], json!(false));
}

#[tokio::test]
async fn a_broken_ai_field_is_refused_without_touching_the_rest() {
    let market = market().await;
    let saved = market
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&market.admin)
        .json(json!({ "ai_cap_eur": "7" }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK);

    for (patch, code) in [
        (json!({ "ai_provider": "hal9000" }), "invalid_provider"),
        (json!({ "ai_cap_eur": "-1" }), "invalid_cap"),
        (json!({ "ai_prices": "nonsense" }), "invalid_prices"),
        (json!({ "ai_openai_base": "ftp://x" }), "invalid_url"),
        // The key travels in a header, so a remote endpoint needs https.
        (
            json!({ "ai_anthropic_base": "http://api.example.com" }),
            "insecure_url",
        ),
        // The address is stored and audited, so it must not carry a password.
        (
            json!({ "ai_anthropic_base": "https://user:secret@api.example.com" }),
            "invalid_url",
        ),
    ] {
        let reply = market
            .app
            .call(Method::PATCH, "/api/settings")
            .cookie(&market.admin)
            .json(patch)
            .send()
            .await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{:?}", reply.json());
        assert_eq!(reply.json()["error"], json!(code));
    }

    // One refused field blocks a valid field of the same patch.
    let refused = market
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&market.admin)
        .json(json!({ "ai_provider": "openai", "ai_cap_eur": "-1" }))
        .send()
        .await;
    assert_eq!(
        refused.status,
        StatusCode::BAD_REQUEST,
        "{:?}",
        refused.json()
    );

    let shown = market
        .app
        .get("/api/settings")
        .cookie(&market.admin)
        .send()
        .await;
    assert_eq!(shown.json()["ai"]["cap_eur"], json!("7"));
    assert_eq!(shown.json()["ai"]["provider"], json!("anthropic"));
}

#[tokio::test]
async fn the_reply_budgets_are_stored_per_job_and_defaulted_when_empty() {
    let market = market().await;

    let shown = market
        .app
        .get("/api/settings")
        .cookie(&market.admin)
        .send()
        .await;
    let ai = &shown.json()["ai"];
    assert_eq!(ai["reply_budget_digest"], json!(""));
    assert_eq!(ai["reply_budget_call"], json!(""));
    assert_eq!(ai["reply_budget_news"], json!(""));
    assert_eq!(ai["reply_budget_ask"], json!(""));
    assert_eq!(ai["reply_budget_discovery"], json!(""));
    assert_eq!(ai["reply_budget_formula"], json!(""));
    assert_eq!(ai["reply_budget_outlook"], json!(""));
    assert_eq!(ai["reply_budget_scan"], json!(""));
    assert_eq!(ai["reply_budget_defaults"]["digest"], json!(2000));
    assert_eq!(ai["reply_budget_defaults"]["call"], json!(1200));
    assert_eq!(ai["reply_budget_defaults"]["news"], json!(1000));
    assert_eq!(ai["reply_budget_defaults"]["ask"], json!(2000));
    assert_eq!(ai["reply_budget_defaults"]["discovery"], json!(2000));
    assert_eq!(ai["reply_budget_defaults"]["formula"], json!(800));
    assert_eq!(ai["reply_budget_defaults"]["outlook"], json!(1500));
    assert_eq!(ai["reply_budget_defaults"]["scan"], json!(2000));

    let saved = market
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&market.admin)
        .json(json!({
            "ai_reply_budget_digest": "2500",
            "ai_reply_budget_call": " 1500 ",
            "ai_reply_budget_formula": "900",
            "ai_reply_budget_scan": "1800",
            "ai_reply_budget_review": "650",
        }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    assert_eq!(saved.json()["ai"]["reply_budget_review"], json!("650"));
    assert_eq!(saved.json()["ai"]["reply_budget_digest"], json!("2500"));
    assert_eq!(saved.json()["ai"]["reply_budget_call"], json!("1500"));
    assert_eq!(saved.json()["ai"]["reply_budget_formula"], json!("900"));
    assert_eq!(saved.json()["ai"]["reply_budget_scan"], json!("1800"));

    let cleared = market
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&market.admin)
        .json(json!({ "ai_reply_budget_digest": "" }))
        .send()
        .await;
    assert_eq!(cleared.status, StatusCode::OK, "{:?}", cleared.json());
    assert_eq!(cleared.json()["ai"]["reply_budget_digest"], json!(""));
    assert_eq!(
        cleared.json()["ai"]["reply_budget_call"],
        json!("1500"),
        "clearing one job keeps the others"
    );
}

#[tokio::test]
async fn the_search_settings_are_stored_and_the_key_is_sealed() {
    let market = market().await;

    let saved = market
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&market.admin)
        .json(json!({
            "ai_exa_key": "exa-secret",
            "ai_scheduled_search": true,
            "ai_search_price_eur": " 0.01 ",
        }))
        .send()
        .await;

    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    let ai = &saved.json()["ai"];
    assert_eq!(ai["exa_key_set"], json!(true));
    assert_eq!(ai["scheduled_search"], json!(true));
    assert_eq!(ai["search_price_eur"], json!("0.01"));
    assert!(ai.get("exa_key").is_none(), "the key never comes back");
    let stored: String = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
        .bind("ai.exa_key")
        .fetch_one(&market.app.state.pool)
        .await
        .expect("the sealed key");
    assert_ne!(stored, "exa-secret");

    let cleared = market
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&market.admin)
        .json(json!({
            "ai_exa_key": "",
            "ai_scheduled_search": false,
            "ai_search_price_eur": "",
        }))
        .send()
        .await;
    assert_eq!(cleared.status, StatusCode::OK, "{:?}", cleared.json());
    let ai = &cleared.json()["ai"];
    assert_eq!(ai["exa_key_set"], json!(false));
    assert_eq!(ai["scheduled_search"], json!(false));
    assert_eq!(ai["search_price_eur"], json!("0.005"));
}

#[tokio::test]
async fn a_search_price_out_of_range_is_refused_without_touching_the_rest() {
    let market = market().await;
    let saved = market
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&market.admin)
        .json(json!({ "ai_search_price_eur": "0.02" }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK);

    for value in ["-0.01", "1.01", "free"] {
        let refused = market
            .app
            .call(Method::PATCH, "/api/settings")
            .cookie(&market.admin)
            .json(json!({ "ai_search_price_eur": value }))
            .send()
            .await;
        assert_eq!(
            refused.status,
            StatusCode::BAD_REQUEST,
            "{value}: {:?}",
            refused.json()
        );
        assert_eq!(refused.json()["error"], json!("invalid_search_price"));
    }

    let shown = market
        .app
        .get("/api/settings")
        .cookie(&market.admin)
        .send()
        .await;
    assert_eq!(shown.json()["ai"]["search_price_eur"], json!("0.02"));
}

#[tokio::test]
async fn a_reply_budget_out_of_range_is_refused_without_touching_the_rest() {
    let market = market().await;
    let saved = market
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&market.admin)
        .json(json!({ "ai_reply_budget_news": "2500" }))
        .send()
        .await;
    assert_eq!(saved.status, StatusCode::OK);

    for value in ["0", "8001", "many"] {
        let refused = market
            .app
            .call(Method::PATCH, "/api/settings")
            .cookie(&market.admin)
            .json(json!({ "ai_reply_budget_digest": value }))
            .send()
            .await;
        assert_eq!(
            refused.status,
            StatusCode::BAD_REQUEST,
            "{value}: {:?}",
            refused.json()
        );
        assert_eq!(refused.json()["error"], json!("invalid_reply_budget"));
    }

    let shown = market
        .app
        .get("/api/settings")
        .cookie(&market.admin)
        .send()
        .await;
    assert_eq!(shown.json()["ai"]["reply_budget_digest"], json!(""));
    assert_eq!(shown.json()["ai"]["reply_budget_news"], json!("2500"));
}
