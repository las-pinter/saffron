//! The write tools: the MCP operations that change the book.
//!
//! Each one reuses the service the HTTP route calls, so the book engine's
//! checks, the role rule, the archived rule, and the audit entry are the same
//! for a person in the browser and an agent at `/mcp`.

use saffron_db::{
    portfolios::{self, Access, Role},
    users::{self, User},
};
use serde_json::Value;

use crate::{
    book::transactions::{self, CreateRequest},
    error::{ApiError, ApiResult},
    prices::{self, ManualPrice},
    state::AppState,
};

use super::{integer, invalid, to_value};

/// Adds one transaction to an account of the portfolio.
pub async fn add_transaction(state: &AppState, user_id: i64, input: &Value) -> ApiResult<Value> {
    let (user, access) = writer(state, user_id, input).await?;
    let request = request_of(input)?;
    to_value(transactions::create_in(state, &user, &access, request).await?)
}

/// Replaces every field of one stored transaction.
pub async fn edit_transaction(state: &AppState, user_id: i64, input: &Value) -> ApiResult<Value> {
    let (user, access) = writer(state, user_id, input).await?;
    let id = integer(input, "transaction_id")?;
    let request = request_of(input)?;
    to_value(transactions::update_in(state, &user, &access, id, request).await?)
}

/// Enters the price of one day by hand; any member may, as the price route says.
pub async fn enter_price(state: &AppState, user_id: i64, input: &Value) -> ApiResult<Value> {
    let user = user_of(state, user_id).await?;
    let instrument_id = integer(input, "instrument_id")?;
    let date = text(input, "date")?;
    let close = text(input, "close")?;
    let body = ManualPrice {
        close: close.to_owned(),
    };
    to_value(prices::enter_in(state, &user, instrument_id, date, body).await?)
}

/// The caller and their editor access to the portfolio a write tool names.
async fn writer(state: &AppState, user_id: i64, input: &Value) -> ApiResult<(User, Access)> {
    let portfolio_id = integer(input, "portfolio_id")?;
    let access = portfolios::access(&state.pool, user_id, portfolio_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if access.role < Role::Editor {
        return Err(ApiError::forbidden(
            "insufficient_role",
            "this needs the editor role on the portfolio",
        ));
    }
    if access.portfolio.archived_at.is_some() {
        return Err(ApiError::conflict(
            "archived",
            "the portfolio is archived; restore it to change it",
        ));
    }
    let user = user_of(state, user_id).await?;
    Ok((user, access))
}

/// The token's user as the services audit it.
async fn user_of(state: &AppState, user_id: i64) -> ApiResult<User> {
    users::by_id(&state.pool, user_id)
        .await?
        .ok_or_else(ApiError::not_found)
}

/// A transaction tool's input as the add and edit routes read it.
fn request_of(input: &Value) -> ApiResult<CreateRequest> {
    serde_json::from_value(input.clone()).map_err(|error| invalid(&error.to_string()))
}

/// One required text of a validated input.
fn text<'a>(input: &'a Value, name: &str) -> ApiResult<&'a str> {
    input
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(&format!("the tool needs a text {name}")))
}
