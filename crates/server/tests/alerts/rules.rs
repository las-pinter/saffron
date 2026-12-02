//! The rule routes: validation, who may read or change them, and an unshared portfolio.

use crate::support::*;

#[tokio::test]
async fn rule_requests_are_validated() {
    let f = growth().await;
    let bad = [
        (
            json!({ "kind": "price_above", "threshold": "10" }),
            "instrument_required",
        ),
        (
            json!({ "kind": "drawdown", "threshold": "10", "instrument_id": f.stock }),
            "instrument_not_allowed",
        ),
        (
            json!({ "kind": "price_above", "instrument_id": 9999, "threshold": "10" }),
            "unknown_instrument",
        ),
        (json!({ "kind": "drawdown" }), "threshold_required"),
        (
            json!({ "kind": "drawdown", "threshold": "0" }),
            "invalid_threshold",
        ),
        (
            json!({ "kind": "drawdown", "threshold": "far" }),
            "invalid_threshold",
        ),
        (
            json!({ "kind": "stale_price", "threshold": "3" }),
            "threshold_not_allowed",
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
}

#[tokio::test]
async fn a_viewer_reads_rules_but_may_not_write_them() {
    let h = household().await;
    let portfolio = portfolio(&h.app, &h.admin, "Home").await;
    let shared = share(&h.app, &h.admin, &portfolio, "member", "viewer").await;
    assert!(shared.status.is_success(), "{:?}", shared.json());
    let path = format!("/api/portfolios/{portfolio}/alerts/rules");

    let read = h.app.get(&path).cookie(&h.member).send().await;
    assert_eq!(read.status, StatusCode::OK, "{:?}", read.json());

    let write = h
        .app
        .post(&path)
        .cookie(&h.member)
        .json(json!({ "kind": "drawdown", "threshold": "10" }))
        .send()
        .await;
    assert_eq!(write.status, StatusCode::FORBIDDEN, "{:?}", write.json());
}

#[tokio::test]
async fn an_editor_may_create_change_and_delete_rules() {
    let h = household().await;
    let portfolio = portfolio(&h.app, &h.admin, "Home").await;
    share(&h.app, &h.admin, &portfolio, "member", "editor").await;
    let path = format!("/api/portfolios/{portfolio}/alerts/rules");

    let created = h
        .app
        .post(&path)
        .cookie(&h.member)
        .json(json!({ "kind": "drawdown", "threshold": "10" }))
        .send()
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    let id = &created.json()["id"];

    let changed = h
        .app
        .call(Method::PATCH, &format!("{path}/{id}"))
        .cookie(&h.member)
        .json(json!({ "threshold": "12.5" }))
        .send()
        .await;
    assert_eq!(changed.status, StatusCode::OK, "{:?}", changed.json());
    assert_eq!(changed.json()["threshold"], json!("12.5"));
    assert_eq!(changed.json()["enabled"], json!(true));

    let deleted = h
        .app
        .call(Method::DELETE, &format!("{path}/{id}"))
        .cookie(&h.member)
        .send()
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn rules_of_an_unshared_portfolio_are_not_found() {
    let h = household().await;
    let admin_portfolio = portfolio(&h.app, &h.admin, "Home").await;

    let reply = h
        .app
        .get(&format!("/api/portfolios/{admin_portfolio}/alerts/rules"))
        .cookie(&h.member)
        .send()
        .await;

    assert_eq!(reply.status, StatusCode::NOT_FOUND);
}
