//! Instrument lookup and adding over HTTP, against a stand-in market that
//! serves recorded responses.

mod common;

use axum::http::{Method, StatusCode};
use common::{
    USER_PASSWORD,
    instrument_steps::{Market, add, instrument_count, lookup, market},
    portfolio_steps::error,
};
use saffron_core::instrument::InstrumentKind;
use saffron_db::instruments::{self, NewInstrument, NewListing};
use serde_json::{Value, json};

#[tokio::test]
async fn an_op_fund_isin_resolves_to_its_yahoo_listing() {
    let market = market().await;

    let reply = lookup(&market, "FI4000315700").await;

    assert_eq!(
        reply.json(),
        json!({
            "isin": "FI4000315700",
            "results": [{
                "provider": "yahoo",
                "symbol": "0P0001DHRJ.F",
                "name": "OP-Suomi Indeksi B",
                "kind": "fund",
                "exchange": "Frankfurt",
                "instrument_id": null,
            }],
        })
    );
}

#[tokio::test]
async fn adding_the_op_fund_stores_it_in_euros() {
    let market = market().await;

    let reply = add(
        &market,
        json!({ "symbol": "0P0001DHRJ.F", "isin": "FI4000315700" }),
    )
    .await;

    assert_eq!(reply.status, StatusCode::CREATED);
    let mut body = reply.json();
    body["id"] = Value::Null;
    assert_eq!(
        body,
        json!({
            "id": null,
            "kind": "fund",
            "name": "OP-Suomi Indeksi B",
            "isin": "FI4000315700",
            "currency": "EUR",
            "asset_class": "equity",
            "region": "europe",
            "stand_in": { "symbol": "^STOXX50E", "chosen": false },
            "created_at": "2026-11-25T12:00:00Z",
            "latest_price": null,
            "listings": [{
                "provider": "yahoo",
                "symbol": "0P0001DHRJ.F",
                "exchange": "Frankfurt",
                "currency": "EUR",
                "is_primary": true,
            }],
        })
    );
}

#[tokio::test]
async fn an_unlisted_fund_isin_finds_the_op_fund() {
    let market = market().await;

    let reply = lookup(&market, "FI4000108436").await;

    assert_eq!(
        reply.json(),
        json!({
            "isin": "FI4000108436",
            "results": [{
                "provider": "op",
                "symbol": "FI4000108436",
                "name": "OP-Metsänomistaja",
                "kind": "fund",
                "exchange": null,
                "instrument_id": null,
            }],
        })
    );
}

#[tokio::test]
async fn an_unlisted_fund_name_finds_the_op_fund() {
    let market = market().await;

    let results = lookup(&market, "metsänomistaja").await.json()["results"].clone();

    assert_eq!(results.as_array().expect("results").len(), 1);
    assert_eq!(results[0]["provider"], json!("op"));
    assert_eq!(results[0]["symbol"], json!("FI4000108436"));
}

#[tokio::test]
async fn the_op_switch_hides_the_op_funds() {
    let market = market().await;

    let saved = market
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&market.admin)
        .json(json!({ "op_funds": false }))
        .send()
        .await;

    assert_eq!(saved.status, StatusCode::OK);
    let results = lookup(&market, "FI4000108436").await.json()["results"].clone();

    assert_eq!(results, json!([]));
}

#[tokio::test]
async fn a_failed_op_read_answers_no_hits() {
    let market = market().await;
    market.yahoo.serve_challenge_page();

    let reply = lookup(&market, "FI4000108436").await;

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json()["results"], json!([]));
}

#[tokio::test]
async fn a_yahoo_hit_is_answered_without_asking_op() {
    let market = market().await;
    let before = market.yahoo.requests();

    let results = lookup(&market, "nokia").await.json()["results"].clone();

    assert_ne!(results.as_array().expect("results").len(), 0);
    assert_eq!(market.yahoo.requests() - before, 1, "only the Yahoo search");
}

#[tokio::test]
async fn a_second_lookup_reuses_the_cached_op_list() {
    let market = market().await;
    lookup(&market, "FI4000108436").await;
    let after_first = market.yahoo.requests();

    let results = lookup(&market, "metsänomistaja").await.json()["results"].clone();

    assert_eq!(results[0]["symbol"], json!("FI4000108436"));
    assert_eq!(
        market.yahoo.requests() - after_first,
        1,
        "the second lookup reads no OP page"
    );
}

#[tokio::test]
async fn an_op_fund_is_found_when_yahoo_fails() {
    let market = market().await;
    market
        .yahoo
        .fail_yahoo_with(StatusCode::SERVICE_UNAVAILABLE);

    let reply = lookup(&market, "FI4000108436").await;

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json()["results"][0]["provider"], json!("op"));
}

#[tokio::test]
async fn a_yahoo_failure_still_answers_when_op_finds_nothing() {
    let market = market().await;
    market
        .yahoo
        .fail_yahoo_with(StatusCode::SERVICE_UNAVAILABLE);

    let reply = lookup(&market, "nothing-known").await;

    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn a_lookup_marks_listings_saffron_already_has() {
    let market = market().await;
    let id = add(&market, json!({ "symbol": "NOKIA.HE" })).await.json()["id"].clone();

    let results = lookup(&market, "nokia").await.json()["results"].clone();

    let already_known: Vec<_> = results
        .as_array()
        .expect("results")
        .iter()
        .filter(|hit| !hit["instrument_id"].is_null())
        .map(|hit| (hit["symbol"].clone(), hit["instrument_id"].clone()))
        .collect();
    assert_eq!(already_known, [(json!("NOKIA.HE"), id)]);
}

#[tokio::test]
async fn adding_a_known_listing_returns_the_existing_instrument() {
    let market = market().await;
    let first = add(&market, json!({ "symbol": "NOKIA.HE" })).await.json();
    let asked = market.yahoo.requests();

    let again = add(&market, json!({ "symbol": "NOKIA.HE" })).await;

    assert_eq!(
        (
            again.status,
            again.json()["id"].clone(),
            instrument_count(&market).await,
            market.yahoo.requests()
        ),
        (StatusCode::OK, first["id"].clone(), 1, asked)
    );
}

#[tokio::test]
async fn a_symbol_in_lower_case_finds_the_same_listing() {
    let market = market().await;
    let first = add(&market, json!({ "symbol": "NOKIA.HE" })).await.json();

    let again = add(&market, json!({ "symbol": "nokia.he" })).await;

    assert_eq!(
        (
            again.status,
            again.json()["id"].clone(),
            instrument_count(&market).await
        ),
        (StatusCode::OK, first["id"].clone(), 1)
    );
}

#[tokio::test]
async fn an_op_hit_creates_a_fund_with_its_isin() {
    let market = market().await;

    let reply = market
        .app
        .post("/api/instruments")
        .cookie(&market.admin)
        .json(json!({
            "provider": "op",
            "symbol": "FI4000108436",
            "isin": "FI4000108436",
        }))
        .send()
        .await;

    assert_eq!(reply.status, StatusCode::CREATED);
    let body = reply.json();
    assert_eq!(body["name"], json!("OP-Metsänomistaja"));
    assert_eq!(body["isin"], json!("FI4000108436"));
    assert_eq!(body["kind"], json!("fund"));
    assert_eq!(body["currency"], json!("EUR"));
    assert_eq!(body["region"], json!("europe"));
    assert_eq!(body["listings"][0]["provider"], json!("op"));
    assert_eq!(body["listings"][0]["symbol"], json!("FI4000108436"));
}

#[tokio::test]
async fn an_op_create_with_another_isin_is_refused() {
    let market = market().await;

    let reply = market
        .app
        .post("/api/instruments")
        .cookie(&market.admin)
        .json(json!({
            "provider": "op",
            "symbol": "FI4000108436",
            "isin": "FI4000315700",
        }))
        .send()
        .await;

    assert_eq!(
        (reply.status, reply.json()["error"].clone()),
        (StatusCode::BAD_REQUEST, json!("isin_mismatch"))
    );
}

#[tokio::test]
async fn an_op_create_finds_a_lowercase_isin() {
    let market = market().await;

    let reply = market
        .app
        .post("/api/instruments")
        .cookie(&market.admin)
        .json(json!({ "provider": " OP ", "symbol": "fi4000108436" }))
        .send()
        .await;

    assert_eq!(reply.status, StatusCode::CREATED);
    assert_eq!(reply.json()["isin"], json!("FI4000108436"));
}

#[tokio::test]
async fn an_op_create_twice_answers_the_same_fund() {
    let market = market().await;

    let first = add(
        &market,
        json!({ "provider": "op", "symbol": "FI4000108436" }),
    )
    .await;
    let count = instrument_count(&market).await;
    let again = add(
        &market,
        json!({ "provider": "op", "symbol": "FI4000108436" }),
    )
    .await;

    assert_eq!(
        (
            first.status,
            again.status,
            again.json()["id"].clone(),
            instrument_count(&market).await,
        ),
        (
            StatusCode::CREATED,
            StatusCode::OK,
            first.json()["id"].clone(),
            count
        )
    );
}

#[tokio::test]
async fn an_op_create_of_an_unlisted_isin_is_refused() {
    let market = market().await;

    let reply = market
        .app
        .post("/api/instruments")
        .cookie(&market.admin)
        .json(json!({ "provider": "op", "symbol": "FI4000315700" }))
        .send()
        .await;

    assert_eq!(
        (reply.status, reply.json()["error"].clone()),
        (StatusCode::BAD_REQUEST, json!("unknown_symbol"))
    );
}

#[tokio::test]
async fn an_op_create_is_refused_when_the_switch_is_off() {
    let market = market().await;
    market
        .app
        .call(Method::PATCH, "/api/settings")
        .cookie(&market.admin)
        .json(json!({ "op_funds": false }))
        .send()
        .await;

    let reply = market
        .app
        .post("/api/instruments")
        .cookie(&market.admin)
        .json(json!({ "provider": "op", "symbol": "FI4000108436" }))
        .send()
        .await;

    assert_eq!(
        (reply.status, reply.json()["error"].clone()),
        (StatusCode::CONFLICT, json!("op_disabled"))
    );
}

#[tokio::test]
async fn an_op_create_answers_when_op_cannot_be_read() {
    let market = market().await;
    market.yahoo.serve_challenge_page();

    let reply = market
        .app
        .post("/api/instruments")
        .cookie(&market.admin)
        .json(json!({ "provider": "op", "symbol": "FI4000108436" }))
        .send()
        .await;

    assert_eq!(
        (reply.status, reply.json()["error"].clone()),
        (StatusCode::BAD_GATEWAY, json!("op_unavailable"))
    );
}

#[tokio::test]
async fn an_op_create_joins_a_fund_that_already_has_its_isin() {
    let market = market().await;
    let id = seed_fund(&market, None).await;

    let reply = add(
        &market,
        json!({ "provider": "op", "symbol": "FI4000108436" }),
    )
    .await;

    let body = reply.json();
    let listings: Vec<_> = body["listings"]
        .as_array()
        .expect("listings")
        .iter()
        .map(|listing| (listing["provider"].clone(), listing["symbol"].clone()))
        .collect();
    assert_eq!(
        (
            reply.status,
            body["id"].clone(),
            body["region"].clone(),
            listings
        ),
        (
            StatusCode::OK,
            json!(id),
            json!("europe"),
            vec![
                (json!("yahoo"), json!("LEGACY")),
                (json!("op"), json!("FI4000108436")),
            ]
        )
    );
}

#[tokio::test]
async fn an_op_create_leaves_the_owners_region_alone() {
    let market = market().await;
    let id = seed_fund(&market, Some("asia")).await;

    let reply = add(
        &market,
        json!({ "provider": "op", "symbol": "FI4000108436" }),
    )
    .await;

    let body = reply.json();
    assert_eq!(
        (reply.status, body["id"].clone(), body["region"].clone()),
        (StatusCode::OK, json!(id), json!("asia"))
    );
}

/// Stores the OP fund's ISIN under a Yahoo listing whose symbol falls back to
/// another region, so a stored OP region is visible in the view.
async fn seed_fund(market: &Market, region: Option<&str>) -> i64 {
    let new = NewInstrument {
        kind: InstrumentKind::Fund,
        name: "OP-Metsänomistaja",
        isin: Some("FI4000108436"),
        currency: "EUR",
    };
    let listing = NewListing {
        provider: "yahoo",
        symbol: "LEGACY",
        exchange: None,
        currency: "EUR",
        timezone: None,
    };
    let now = "2026-01-01T00:00:00Z".parse().expect("timestamp");
    let id = instruments::create(&market.app.state.pool, new, listing, now)
        .await
        .expect("the seeded fund");
    if let Some(region) = region {
        instruments::set_classification(&market.app.state.pool, id, "equity", region)
            .await
            .expect("the owner's classification");
    }
    id
}

#[tokio::test]
async fn a_manual_instrument_is_stored_with_no_listing() {
    let market = market().await;

    let reply = add(
        &market,
        json!({
            "provider": "manual",
            "name": "  Private Fund  ",
            "currency": "eur",
            "kind": "fund",
            "isin": "FI4000108436",
        }),
    )
    .await;

    assert_eq!(reply.status, StatusCode::CREATED);
    let body = reply.json();
    assert_eq!(
        (
            body["name"].clone(),
            body["currency"].clone(),
            body["kind"].clone(),
            body["isin"].clone(),
            body["asset_class"].clone(),
            body["region"].clone(),
            body["listings"].clone(),
        ),
        (
            json!("Private Fund"),
            json!("EUR"),
            json!("fund"),
            json!("FI4000108436"),
            json!("equity"),
            json!("other"),
            json!([]),
        )
    );
}

#[tokio::test]
async fn a_manual_instrument_defaults_to_a_fund() {
    let market = market().await;

    let reply = add(
        &market,
        json!({ "provider": "manual", "name": "Private Fund", "currency": "EUR" }),
    )
    .await;

    let body = reply.json();
    assert_eq!(
        (body["kind"].clone(), body["listings"].clone()),
        (json!("fund"), json!([]))
    );
}

#[tokio::test]
async fn a_manual_instrument_needs_a_name() {
    let market = market().await;

    let reply = add(
        &market,
        json!({ "provider": "manual", "name": "   ", "currency": "EUR" }),
    )
    .await;

    assert_eq!(
        error(&reply),
        (StatusCode::BAD_REQUEST, json!("invalid_name"))
    );
}

#[tokio::test]
async fn a_manual_currency_is_three_letters() {
    let market = market().await;

    let reply = add(
        &market,
        json!({ "provider": "manual", "name": "Private Fund", "currency": "EURO" }),
    )
    .await;

    assert_eq!(
        error(&reply),
        (StatusCode::BAD_REQUEST, json!("invalid_currency"))
    );
}

#[tokio::test]
async fn a_manual_kind_is_checked() {
    let market = market().await;

    let reply = add(
        &market,
        json!({
            "provider": "manual",
            "name": "Private Fund",
            "currency": "EUR",
            "kind": "wizardry",
        }),
    )
    .await;

    assert_eq!(
        error(&reply),
        (StatusCode::BAD_REQUEST, json!("invalid_kind"))
    );
}

#[tokio::test]
async fn a_manual_name_has_at_most_120_characters() {
    let market = market().await;

    let reply = add(
        &market,
        json!({ "provider": "manual", "name": "x".repeat(121), "currency": "EUR" }),
    )
    .await;

    assert_eq!(
        error(&reply),
        (StatusCode::BAD_REQUEST, json!("invalid_name"))
    );
}

#[tokio::test]
async fn a_manual_name_carries_no_control_characters() {
    let market = market().await;

    let reply = add(
        &market,
        json!({ "provider": "manual", "name": "Private\nFund", "currency": "EUR" }),
    )
    .await;

    assert_eq!(
        error(&reply),
        (StatusCode::BAD_REQUEST, json!("invalid_name"))
    );
}

#[tokio::test]
async fn a_manual_kind_ignores_case() {
    let market = market().await;

    let reply = add(
        &market,
        json!({
            "provider": "manual",
            "name": "Private Fund",
            "currency": "EUR",
            "kind": "Fund",
        }),
    )
    .await;

    assert_eq!(
        (reply.status, reply.json()["kind"].clone()),
        (StatusCode::CREATED, json!("fund"))
    );
}

#[tokio::test]
async fn a_manual_isin_is_not_shared() {
    let market = market().await;
    let body = json!({ "provider": "manual", "name": "Private Fund", "currency": "EUR", "isin": "FI4000108436" });

    let first = add(&market, body.clone()).await;
    let again = add(&market, body).await;

    assert_eq!(
        (first.status, again.status, again.json()["error"].clone()),
        (
            StatusCode::CREATED,
            StatusCode::CONFLICT,
            json!("isin_taken")
        )
    );
}

#[tokio::test]
async fn a_manual_instrument_is_audited() {
    let market = market().await;

    add(
        &market,
        json!({ "provider": "manual", "name": "Private Fund", "currency": "EUR" }),
    )
    .await;

    let row: (String, String, String) =
        sqlx::query_as("SELECT action, target, detail FROM audit_log ORDER BY id DESC LIMIT 1")
            .fetch_one(&market.app.state.pool)
            .await
            .expect("audit");
    assert_eq!(
        row,
        (
            "instrument.create".to_owned(),
            "Private Fund".to_owned(),
            r#"{"name":"Private Fund"}"#.to_owned()
        )
    );
}

#[tokio::test]
async fn a_manual_instrument_appears_in_the_book() {
    let market = market().await;
    let portfolio = common::portfolio_steps::portfolio(&market.app, &market.admin, "Home").await;
    let account = common::book_steps::account(
        &market.app,
        &market.admin,
        &portfolio,
        json!({ "name": "Brokerage", "kind": "book_entry" }),
    )
    .await;
    let id = add(
        &market,
        json!({ "provider": "manual", "name": "Private Fund", "currency": "EUR" }),
    )
    .await
    .json()["id"]
        .as_i64()
        .expect("instrument id");

    common::book_steps::record(
        &market.app,
        &market.admin,
        &portfolio,
        json!({
            "account_id": account,
            "instrument_id": id,
            "kind": "buy",
            "date": "2026-11-25",
            "quantity": "10",
            "price": "5",
        }),
    )
    .await;
    let holdings = common::book_steps::holdings(&market.app, &market.admin, &portfolio).await;
    let holding =
        common::book_steps::holding_of(common::book_steps::state_of(&holdings, account), id);

    assert_eq!(holding["instrument_id"].as_i64(), Some(id));
}

#[tokio::test]
async fn an_unknown_provider_is_refused() {
    let market = market().await;

    let reply = market
        .app
        .post("/api/instruments")
        .cookie(&market.admin)
        .json(json!({ "provider": "bogus", "symbol": "NOKIA.HE" }))
        .send()
        .await;

    assert_eq!(
        (reply.status, reply.json()["error"].clone()),
        (StatusCode::BAD_REQUEST, json!("unknown_provider"))
    );
}

#[tokio::test]
async fn an_unknown_symbol_is_refused() {
    let market = market().await;

    let reply = add(&market, json!({ "symbol": "NOSUCH123XX" })).await;

    assert_eq!(
        error(&reply),
        (StatusCode::BAD_REQUEST, json!("unknown_symbol"))
    );
}

#[tokio::test]
async fn a_symbol_with_spaces_is_refused() {
    let market = market().await;

    let reply = add(&market, json!({ "symbol": "NOKIA HE" })).await;

    assert_eq!(
        error(&reply),
        (StatusCode::BAD_REQUEST, json!("invalid_symbol"))
    );
}

#[tokio::test]
async fn a_blank_lookup_is_refused() {
    let market = market().await;

    let reply = lookup(&market, "   ").await;

    assert_eq!(
        error(&reply),
        (StatusCode::BAD_REQUEST, json!("invalid_query"))
    );
}

#[tokio::test]
async fn a_lookup_needs_its_query() {
    let market = market().await;

    let reply = market
        .app
        .get("/api/instruments/lookup")
        .cookie(&market.admin)
        .send()
        .await;

    assert_eq!(
        error(&reply),
        (StatusCode::BAD_REQUEST, json!("invalid_query"))
    );
}

#[tokio::test]
async fn a_rate_limited_provider_is_reported_as_unavailable() {
    let market = market().await;
    market.yahoo.fail_with(StatusCode::TOO_MANY_REQUESTS);

    let reply = lookup(&market, "nokia").await;

    assert_eq!(
        error(&reply),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            json!("provider_unavailable")
        )
    );
}

#[tokio::test]
async fn an_unreadable_provider_answer_is_a_bad_gateway() {
    let market = market().await;
    market.yahoo.fail_with(StatusCode::NO_CONTENT);

    let reply = add(&market, json!({ "symbol": "NOKIA.HE" })).await;

    assert_eq!(
        error(&reply),
        (StatusCode::BAD_GATEWAY, json!("provider_error"))
    );
}

#[tokio::test]
async fn a_member_may_add_an_instrument() {
    let market = market().await;
    market.app.create_user(&market.admin, "member").await;
    let member = market
        .app
        .login("member", USER_PASSWORD)
        .await
        .session_cookie()
        .expect("cookie");

    let reply = market
        .app
        .post("/api/instruments")
        .cookie(&member)
        .json(json!({ "symbol": "NOKIA.HE" }))
        .send()
        .await;

    assert_eq!(reply.status, StatusCode::CREATED);
}

#[tokio::test]
async fn an_added_instrument_is_shown_by_id() {
    let market = market().await;
    let added = add(&market, json!({ "symbol": "NOKIA.HE" })).await.json();

    let shown = market
        .app
        .get(&format!("/api/instruments/{}", added["id"]))
        .cookie(&market.admin)
        .send()
        .await
        .json();

    assert_eq!(shown, added);
}

#[tokio::test]
async fn an_unknown_instrument_is_404() {
    let market = market().await;
    add(&market, json!({ "symbol": "NOKIA.HE" })).await;

    let reply = market
        .app
        .get("/api/instruments/999")
        .cookie(&market.admin)
        .send()
        .await;

    assert_eq!(reply.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn instruments_need_a_session() {
    let market = market().await;

    let found = market
        .app
        .get("/api/instruments/lookup?q=nokia")
        .send()
        .await;
    let added = market
        .app
        .post("/api/instruments")
        .json(json!({ "symbol": "NOKIA.HE" }))
        .send()
        .await;

    assert_eq!(
        (found.status, added.status, market.yahoo.requests()),
        (StatusCode::UNAUTHORIZED, StatusCode::UNAUTHORIZED, 0)
    );
}

#[tokio::test]
async fn adding_an_instrument_is_audited() {
    let market = market().await;

    add(&market, json!({ "symbol": "0P0001DHRJ.F" })).await;

    let row: (String, String, String) =
        sqlx::query_as("SELECT action, target, detail FROM audit_log ORDER BY id DESC LIMIT 1")
            .fetch_one(&market.app.state.pool)
            .await
            .expect("audit");
    assert_eq!(
        row,
        (
            "instrument.create".to_owned(),
            "OP-Suomi Indeksi B".to_owned(),
            r#"{"symbol":"0P0001DHRJ.F"}"#.to_owned()
        )
    );
}

#[tokio::test]
async fn a_listing_quoted_in_pence_is_valued_in_pounds() {
    let market = market().await;

    let body = add(&market, json!({ "symbol": "VOD.L" })).await.json();

    assert_eq!(
        (
            body["currency"].clone(),
            body["listings"][0]["currency"].clone()
        ),
        (json!("GBP"), json!("GBX"))
    );
}

#[tokio::test]
async fn an_index_cannot_be_added() {
    let market = market().await;

    let reply = add(&market, json!({ "symbol": "^OMXH25" })).await;

    assert_eq!(
        (error(&reply), instrument_count(&market).await),
        ((StatusCode::BAD_REQUEST, json!("unsupported_kind")), 0)
    );
}

#[tokio::test]
async fn a_symbol_that_walks_the_path_is_refused() {
    let market = market().await;

    let replies = [
        add(&market, json!({ "symbol": ".." })).await,
        add(&market, json!({ "symbol": "a/b" })).await,
    ];

    assert_eq!(
        (
            error(&replies[0]),
            error(&replies[1]),
            market.yahoo.requests()
        ),
        (
            (StatusCode::BAD_REQUEST, json!("invalid_symbol")),
            (StatusCode::BAD_REQUEST, json!("invalid_symbol")),
            0
        )
    );
}
