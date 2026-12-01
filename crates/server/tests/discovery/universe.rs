//! The universe: hand management, fee validation, and the seed.

use axum::http::{Method, StatusCode};
use saffron_server::discovery::seed;
use serde_json::json;

use crate::support::{ALPHA, fixture, instrument};

/// The universe can be added to, have its fee changed, and be removed from.
#[tokio::test]
async fn the_universe_is_managed_by_hand() {
    let f = fixture().await;
    let alpha = instrument(&f.app, "Alpha ETF", "ALPHA.DE", ALPHA).await;

    let added = f
        .app
        .post("/api/universe")
        .cookie(&f.cookie)
        .json(json!({ "instrument_id": alpha, "fee_percent": "0.2" }))
        .send()
        .await;
    assert_eq!(added.status, StatusCode::CREATED, "{:?}", added.json());
    assert_eq!(added.json()["fee_percent"], "0.2");

    // A second add keeps the first fee and answers 200.
    let again = f
        .app
        .post("/api/universe")
        .cookie(&f.cookie)
        .json(json!({ "instrument_id": alpha, "fee_percent": "0.9" }))
        .send()
        .await;
    assert_eq!(again.status, StatusCode::OK, "{:?}", again.json());
    assert_eq!(again.json()["fee_percent"], "0.2");
    let audits: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'universe.add'")
            .fetch_one(&f.app.state.pool)
            .await
            .expect("the audit log");
    assert_eq!(audits, 1);

    let patched = f
        .app
        .call(Method::PATCH, &format!("/api/universe/{alpha}"))
        .cookie(&f.cookie)
        .json(json!({ "fee_percent": "0.35" }))
        .send()
        .await;
    assert_eq!(patched.status, StatusCode::OK, "{:?}", patched.json());
    assert_eq!(patched.json()["fee_percent"], "0.35");
    let cleared = f
        .app
        .call(Method::PATCH, &format!("/api/universe/{alpha}"))
        .cookie(&f.cookie)
        .json(json!({ "fee_percent": null }))
        .send()
        .await;
    assert_eq!(cleared.status, StatusCode::OK, "{:?}", cleared.json());
    assert_eq!(cleared.json()["fee_percent"], serde_json::Value::Null);

    let listed = f.app.get("/api/universe").cookie(&f.cookie).send().await;
    assert_eq!(listed.status, StatusCode::OK, "{:?}", listed.json());
    assert_eq!(listed.json().as_array().expect("items").len(), 1);

    let removed = f
        .app
        .call(Method::DELETE, &format!("/api/universe/{alpha}"))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT);
    let gone = f.app.get("/api/universe").cookie(&f.cookie).send().await;
    assert_eq!(
        gone.json().as_array().expect("items"),
        &Vec::<serde_json::Value>::new()
    );
}

/// A malformed fee, an unknown instrument, and an unknown row are refused.
#[tokio::test]
async fn a_bad_fee_or_an_unknown_instrument_is_refused() {
    let f = fixture().await;
    let alpha = instrument(&f.app, "Alpha ETF", "ALPHA.DE", ALPHA).await;

    for fee in ["abc", "-1", "101"] {
        let reply = f
            .app
            .post("/api/universe")
            .cookie(&f.cookie)
            .json(json!({ "instrument_id": alpha, "fee_percent": fee }))
            .send()
            .await;
        assert_eq!(
            reply.status,
            StatusCode::BAD_REQUEST,
            "{fee}: {:?}",
            reply.json()
        );
        assert_eq!(reply.json()["error"], "invalid_fee");
    }
    let unknown = f
        .app
        .post("/api/universe")
        .cookie(&f.cookie)
        .json(json!({ "instrument_id": 9999 }))
        .send()
        .await;
    assert_eq!(unknown.status, StatusCode::BAD_REQUEST);
    assert_eq!(unknown.json()["error"], "unknown_instrument");

    // An empty patch is refused; null is how a fee is cleared.
    let added = f
        .app
        .post("/api/universe")
        .cookie(&f.cookie)
        .json(json!({ "instrument_id": alpha, "fee_percent": "0.2" }))
        .send()
        .await;
    assert_eq!(added.status, StatusCode::CREATED, "{:?}", added.json());
    let empty = f
        .app
        .call(Method::PATCH, &format!("/api/universe/{alpha}"))
        .cookie(&f.cookie)
        .json(json!({}))
        .send()
        .await;
    assert_eq!(empty.status, StatusCode::BAD_REQUEST, "{:?}", empty.json());
    assert_eq!(empty.json()["error"], "invalid_fee");
    let cleared = f
        .app
        .call(Method::PATCH, &format!("/api/universe/{alpha}"))
        .cookie(&f.cookie)
        .json(json!({ "fee_percent": null }))
        .send()
        .await;
    assert_eq!(cleared.status, StatusCode::OK, "{:?}", cleared.json());
    assert_eq!(cleared.json()["fee_percent"], serde_json::Value::Null);

    let missing = f
        .app
        .call(Method::PATCH, "/api/universe/9999")
        .cookie(&f.cookie)
        .json(json!({ "fee_percent": "0.1" }))
        .send()
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
}

/// The seed is written once, and a name the owner removed does not return.
#[tokio::test]
async fn the_seed_is_written_once() {
    let f = fixture().await;

    let added = seed::ensure(&f.app.state).await.expect("the seed");
    assert!(added > 20, "only {added} seeded");
    let again = seed::ensure(&f.app.state).await.expect("the second seed");
    assert_eq!(again, 0);

    let listed = f.app.get("/api/universe").cookie(&f.cookie).send().await;
    let items = listed.json();
    let items = items.as_array().expect("items");
    assert_eq!(items.len(), added);
    let op = items
        .iter()
        .find(|item| item["isin"] == "FI4000315700")
        .expect("the OP fund");
    assert_eq!(op["name"], "OP-Suomi Indeksi B");
    assert_eq!(op["symbol"], "0P0001DHRJ.F");
    let world = items
        .iter()
        .find(|item| item["isin"] == "IE00B4L5Y983")
        .expect("the world fund");
    assert_eq!(world["fee_percent"], "0.2");
    assert_eq!(world["asset_class"], "equity");
    assert_eq!(world["region"], "global");
    // A stock carries no stored classification; the view derives one.
    let nokia = items
        .iter()
        .find(|item| item["symbol"] == "NOKIA.HE")
        .expect("Nokia");
    assert_eq!(nokia["asset_class"], "equity");
    assert_eq!(nokia["region"], "europe");

    let removed = f
        .app
        .call(
            Method::DELETE,
            &format!("/api/universe/{}", op["instrument_id"]),
        )
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT);
    seed::ensure(&f.app.state).await.expect("the third seed");
    let listed = f.app.get("/api/universe").cookie(&f.cookie).send().await;
    assert_eq!(
        listed.json().as_array().expect("items").len(),
        items.len() - 1
    );
}

/// A signed-out request is refused.
#[tokio::test]
async fn the_universe_needs_a_session() {
    let f = fixture().await;

    let reply = f.app.get("/api/universe").send().await;

    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
}

/// A seed entry whose listing already exists without its ISIN joins that
/// instrument instead of colliding with it.
#[tokio::test]
async fn the_seed_joins_an_existing_listing() {
    let f = fixture().await;
    // Added by a ticker lookup: the seed's Yahoo listing, no ISIN.
    let existing = instrument(&f.app, "iShares Core MSCI World", "EUNL.DE", ALPHA).await;
    // A bond fund that reached the installation without its classification.
    let bond = instrument(&f.app, "Global Aggregate Bond", "EUNA.DE", ALPHA).await;

    seed::ensure(&f.app.state).await.expect("the seed");

    let listed = f.app.get("/api/universe").cookie(&f.cookie).send().await;
    let items = listed.json();
    let world: Vec<_> = items
        .as_array()
        .expect("items")
        .iter()
        .filter(|item| item["symbol"] == "EUNL.DE")
        .collect();
    assert_eq!(world.len(), 1, "{items}");
    assert_eq!(world[0]["instrument_id"], existing);
    assert_eq!(world[0]["fee_percent"], "0.2");
    let bond_item = items
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["instrument_id"] == bond)
        .expect("the existing bond fund");
    assert_eq!(bond_item["asset_class"], "bond");
    assert_eq!(bond_item["region"], "global");
    let listings: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM instrument_listings WHERE symbol IN ('EUNL.DE', 'EUNA.DE')",
    )
    .fetch_one(&f.app.state.pool)
    .await
    .expect("the listings");
    assert_eq!(listings, 2);
}

/// Only an administrator changes the universe.
#[tokio::test]
async fn only_an_administrator_edits_the_universe() {
    let household = crate::common::portfolio_steps::household().await;
    let alpha = instrument(&household.app, "Alpha ETF", "ALPHA.DE", ALPHA).await;

    let refused = household
        .app
        .post("/api/universe")
        .cookie(&household.member)
        .json(json!({ "instrument_id": alpha }))
        .send()
        .await;
    assert_eq!(
        refused.status,
        StatusCode::FORBIDDEN,
        "{:?}",
        refused.json()
    );

    let allowed = household
        .app
        .post("/api/universe")
        .cookie(&household.admin)
        .json(json!({ "instrument_id": alpha }))
        .send()
        .await;
    assert_eq!(allowed.status, StatusCode::CREATED, "{:?}", allowed.json());
}
