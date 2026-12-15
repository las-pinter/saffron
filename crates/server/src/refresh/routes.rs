//! The administrator route that runs the market refresh on demand.

use axum::{Json, Router, extract::State, routing::post};
use saffron_db::audit;

use crate::{auth::extract::AdminUser, error::ApiResult, state::AppState, users::record_audit};

use super::{Refreshed, force};

/// The route that refreshes prices on demand.
pub fn routes() -> Router<AppState> {
    Router::new().route("/prices/refresh", post(refresh_now))
}

/// `POST /api/prices/refresh`: asks the providers for every listing now, ignoring
/// the scheduled due windows.
async fn refresh_now(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
) -> ApiResult<Json<Refreshed>> {
    let done = force(&state).await?;
    let detail = serde_json::json!({
        "quotes": done.quotes,
        "history": done.history,
        "fx": done.fx,
        "breakdowns": done.breakdowns,
        "failed": done.failed,
    })
    .to_string();
    record_audit(
        &state,
        audit::Entry {
            user_id: Some(admin.user.id),
            action: "prices.refresh",
            target: None,
            detail: Some(&detail),
        },
    )
    .await;
    Ok(Json(done))
}
