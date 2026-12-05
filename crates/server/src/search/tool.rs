//! The web search tool the AI features call: one bounded Exa run, costed and
//! with its page text defused.

use axum::http::StatusCode;
use serde_json::Value;

use crate::{
    error::{ApiError, ApiResult},
    state::AppState,
};

use super::{Exa, SearchError, SearchHit};

/// Runs one search for `user_id` and answers its hits.
pub(crate) async fn run(state: &AppState, user_id: Option<i64>, input: &Value) -> ApiResult<Value> {
    let Some(key) = super::settings::key(state).await? else {
        return Err(ApiError::bad_request(
            "search_not_configured",
            "the Exa search key is not set",
        ));
    };
    let base = super::settings::base(state).await?;
    let exa = Exa::new(&base, &key).map_err(failure)?;
    let query = input
        .get("query")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let price = crate::ai::check_search_cap(state, user_id).await?;
    let started = std::time::Instant::now();
    let outcome = exa.search(query).await;
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    match outcome {
        Ok(hits) => {
            crate::ai::log_search(state, user_id, price, duration_ms, None).await;
            let hits: Vec<SearchHit> = hits.into_iter().map(defused).collect();
            serde_json::to_value(hits).map_err(|error| {
                ApiError::internal(format!("the search answer cannot be shown: {error}"))
            })
        }
        Err(error) => {
            let api = failure(error);
            crate::ai::log_search(state, user_id, price, duration_ms, Some(api.code())).await;
            Err(api)
        }
    }
}

/// The hit with its text defused, so a page cannot forge a prompt marker.
fn defused(hit: SearchHit) -> SearchHit {
    SearchHit {
        title: saffron_ai::prompt::defused(&hit.title),
        text: saffron_ai::prompt::defused(&hit.text),
        ..hit
    }
}

/// The API error a search failure stands for.
fn failure(error: SearchError) -> ApiError {
    match error {
        SearchError::NotConfigured => {
            ApiError::bad_request("search_not_configured", "the Exa search key is not set")
        }
        SearchError::BadQuery(why) => ApiError::bad_request("invalid_search_query", why),
        SearchError::RateLimited => ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "search_rate_limited",
            "Exa is rate limited; try again later",
        ),
        SearchError::Refused(why) => ApiError::new(
            StatusCode::BAD_GATEWAY,
            "search_refused",
            format!("Exa refused the search: {why}"),
        ),
        SearchError::Unavailable(why) => ApiError::new(
            StatusCode::BAD_GATEWAY,
            "search_unavailable",
            format!("Exa could not be reached: {why}"),
        ),
        SearchError::BadResponse(why) => ApiError::new(
            StatusCode::BAD_GATEWAY,
            "search_invalid",
            format!("Exa answered something unreadable: {why}"),
        ),
    }
}
