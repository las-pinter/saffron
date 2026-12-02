//! The read endpoint: a portfolio's news, scoped to one instrument on request.

use axum::http::StatusCode;
use saffron_server::news;
use serde_json::json;

use crate::support::fixture;

#[tokio::test]
async fn the_list_can_be_scoped_to_one_instrument() {
    let f = fixture().await;
    news::tick(&f.app.state).await.expect("tick");

    let scoped = f
        .app
        .get(&format!(
            "/api/portfolios/{}/news?instrument_id={}",
            f.portfolio.as_i64().expect("portfolio id"),
            f.nokia
        ))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(scoped.status, StatusCode::OK, "{:?}", scoped.json());
    assert_eq!(
        scoped.json().as_array().expect("a list").len(),
        2,
        "the held instrument's items are listed"
    );
    let stranger = f
        .app
        .get(&format!(
            "/api/portfolios/{}/news?instrument_id=9999",
            f.portfolio.as_i64().expect("portfolio id")
        ))
        .cookie(&f.cookie)
        .send()
        .await;
    assert_eq!(stranger.json(), json!([]), "an unheld instrument has none");
}
