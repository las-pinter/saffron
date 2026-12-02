//! The inbox's read state and the unread count.

use crate::support::*;

#[tokio::test]
async fn an_alert_can_be_marked_read() {
    let f = growth().await;
    rule(
        &f,
        json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50" }),
    )
    .await;
    let fired = run(&f).await;
    assert_eq!(unread(&f).await, 1);

    let marked = f
        .app
        .post(&path(
            &f,
            &format!("/alerts/{}/read", fired[0]["id"].as_i64().expect("id")),
        ))
        .cookie(&f.cookie)
        .send()
        .await;

    assert_eq!(marked.status, StatusCode::NO_CONTENT);
    assert_eq!(unread(&f).await, 0);
    let listed = inbox(&f).await;
    assert_eq!(listed[0]["read_at"], json!("2026-11-25T12:00:00Z"));
}

#[tokio::test]
async fn marking_all_read_clears_the_count() {
    let f = growth().await;
    rule(
        &f,
        json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50" }),
    )
    .await;
    rule(
        &f,
        json!({ "kind": "price_below", "instrument_id": f.stock, "threshold": "65" }),
    )
    .await;
    assert_eq!(run(&f).await.len(), 2);
    assert_eq!(unread(&f).await, 2);

    let marked = f
        .app
        .post(&path(&f, "/alerts/read"))
        .cookie(&f.cookie)
        .send()
        .await;

    assert_eq!(marked.status, StatusCode::NO_CONTENT);
    assert_eq!(unread(&f).await, 0);
    for alert in inbox(&f).await {
        assert_ne!(alert["read_at"], Value::Null, "{alert}");
    }
}

#[tokio::test]
async fn a_viewer_cannot_mark_alerts_read() {
    let h = household().await;
    let portfolio = portfolio(&h.app, &h.admin, "Home").await;
    share(&h.app, &h.admin, &portfolio, "member", "viewer").await;

    let reply = h
        .app
        .post(&format!("/api/portfolios/{portfolio}/alerts/read"))
        .cookie(&h.member)
        .send()
        .await;

    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{:?}", reply.json());
}

#[tokio::test]
async fn an_unknown_alert_is_not_found() {
    let f = growth().await;

    let reply = f
        .app
        .post(&path(&f, "/alerts/999/read"))
        .cookie(&f.cookie)
        .send()
        .await;

    assert_eq!(reply.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_inbox_lists_the_newest_alerts_first() {
    let f = growth().await;
    rule(
        &f,
        json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50" }),
    )
    .await;
    let first = run(&f).await;
    assert_eq!(first.len(), 1);
    assert_eq!(first[0]["instrument_name"], json!("Nokia"));
    assert_eq!(first[0]["instrument_currency"], json!("EUR"));
    f.app.advance(SignedDuration::from_secs(11 * 60 * 60));
    assert_eq!(run(&f).await, Vec::<Value>::new());
    f.app.advance(SignedDuration::from_secs(11 * 60 * 60));
    assert_eq!(run(&f).await, Vec::<Value>::new());
    f.app.advance(SignedDuration::from_secs(3 * 60 * 60 + 60));
    assert_eq!(run(&f).await.len(), 1);

    let listed = inbox(&f).await;

    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0]["fired_at"], json!("2026-11-26T13:01:00Z"));
    assert_eq!(listed[1]["fired_at"], json!("2026-11-25T12:00:00Z"));
    assert_eq!(listed[0]["instrument_name"], json!("Nokia"));
    assert_eq!(listed[0]["instrument_currency"], json!("EUR"));
}

#[tokio::test]
async fn the_inbox_can_list_only_unread() {
    let f = growth().await;
    rule(
        &f,
        json!({ "kind": "price_above", "instrument_id": f.stock, "threshold": "50" }),
    )
    .await;
    assert_eq!(run(&f).await.len(), 1);

    let before = f
        .app
        .get(&path(&f, "/alerts?unread=true"))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(before.json().as_array().map(Vec::len), Some(1));

    f.app
        .post(&path(&f, "/alerts/read"))
        .cookie(&f.cookie)
        .send()
        .await;

    let after = f
        .app
        .get(&path(&f, "/alerts?unread=true"))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(after.json(), json!([]));
    let all = f
        .app
        .get(&path(&f, "/alerts?unread=false"))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(all.json().as_array().map(Vec::len), Some(1));
}
