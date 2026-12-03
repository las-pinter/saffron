//! Portfolio transactions over HTTP. Every write is checked by the book engine
//! before it is stored, so the stored rows always form a valid book.

use axum::{Json, extract::State, http::StatusCode};
use rust_decimal::Decimal;
use saffron_core::book as engine;
use saffron_db::{
    accounts::{self, Account},
    decimal,
    portfolios::Access,
    transactions::{self, Transaction},
    users::User,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::extract::CurrentUser,
    error::{ApiError, ApiResult},
    portfolios::{self, guard::PortfolioAccess},
    request::{JsonBody, PathParam, QueryParam},
    state::AppState,
    users::record_audit,
};

mod check;
mod validate;

use self::{
    check::check_book,
    validate::{CANDIDATE, Parsed, new_transaction, parse_request},
};
use super::{engine_accounts, engine_transactions};

/// Longest note, in characters.
pub const MAX_NOTE_CHARS: usize = 1000;

/// A transaction as the API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransactionView {
    /// Row id.
    pub id: i64,
    /// The account it belongs to.
    pub account_id: i64,
    /// The security, for the kinds that name one.
    pub instrument_id: Option<i64>,
    /// What it did.
    pub kind: String,
    /// The day it happened.
    pub date: String,
    /// Units; for a split, the new-per-old ratio.
    pub quantity: Option<String>,
    /// Price per unit in `currency`.
    pub price: Option<String>,
    /// Cash amount before fees, in `currency`.
    pub amount: Option<String>,
    /// The charge, in `currency`.
    pub fee: String,
    /// The ISO 4217 currency of the amounts.
    pub currency: String,
    /// Account-currency units per unit of `currency`, when they differ.
    pub fx_rate: Option<String>,
    /// A free-text note.
    pub note: Option<String>,
}

fn text(value: Option<Decimal>) -> Option<String> {
    value.map(decimal::to_text)
}

impl TransactionView {
    pub(crate) fn new(id: i64, transaction: &engine::Transaction) -> Self {
        Self {
            id,
            account_id: transaction.account_id,
            instrument_id: transaction.instrument_id,
            kind: transaction.kind.as_str().to_owned(),
            date: transaction.date.to_string(),
            quantity: text(transaction.quantity),
            price: text(transaction.price),
            amount: text(transaction.amount),
            fee: decimal::to_text(transaction.fee),
            currency: transaction.currency.clone(),
            fx_rate: text(transaction.fx_rate),
            note: None,
        }
    }

    pub(crate) fn stored(transaction: &Transaction) -> Self {
        Self {
            id: transaction.id,
            account_id: transaction.account_id,
            instrument_id: transaction.instrument_id,
            kind: transaction.kind.as_str().to_owned(),
            date: transaction.date.to_string(),
            quantity: text(transaction.quantity),
            price: text(transaction.price),
            amount: text(transaction.amount),
            fee: decimal::to_text(transaction.fee),
            currency: transaction.currency.clone(),
            fx_rate: text(transaction.fx_rate),
            note: transaction.note.clone(),
        }
    }
}

/// Query of `GET /api/portfolios/{portfolio_id}/transactions`.
#[derive(Debug, Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    account_id: Option<i64>,
}

/// Body of `POST /api/portfolios/{portfolio_id}/transactions`.
#[derive(Debug, Deserialize)]
pub struct CreateRequest {
    account_id: i64,
    #[serde(default)]
    instrument_id: Option<i64>,
    kind: String,
    date: String,
    #[serde(default)]
    quantity: Option<String>,
    #[serde(default)]
    price: Option<String>,
    #[serde(default)]
    amount: Option<String>,
    #[serde(default)]
    fee: Option<String>,
    #[serde(default)]
    currency: Option<String>,
    #[serde(default)]
    fx_rate: Option<String>,
    #[serde(default)]
    note: Option<String>,
}

/// `GET /api/portfolios/{portfolio_id}/transactions[?account_id=…]`
pub async fn list(
    State(state): State<AppState>,
    access: PortfolioAccess,
    QueryParam(query): QueryParam<ListQuery>,
) -> ApiResult<Json<Vec<TransactionView>>> {
    let portfolio_id = access.0.portfolio.id;
    let rows = match query.account_id {
        Some(account_id) => {
            transactions::list_for_account(&state.pool, portfolio_id, account_id).await?
        }
        None => transactions::list(&state.pool, portfolio_id).await?,
    };
    Ok(Json(rows.iter().map(TransactionView::stored).collect()))
}

/// `POST /api/portfolios/{portfolio_id}/transactions`
pub async fn create(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
    JsonBody(request): JsonBody<CreateRequest>,
) -> ApiResult<(StatusCode, Json<TransactionView>)> {
    let view = create_in(&state, &session.user, &access.0, request).await?;
    Ok((StatusCode::CREATED, Json(view)))
}

/// Adds `request` to the portfolio for `user`; the route and the MCP write tool
/// share it.
pub async fn create_in(
    state: &AppState,
    user: &User,
    access: &Access,
    request: CreateRequest,
) -> ApiResult<TransactionView> {
    let portfolio_id = access.portfolio.id;
    let account = accounts::get(&state.pool, portfolio_id, request.account_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let parsed = parse_request(state, &account, &request, CANDIDATE).await?;
    let new = new_transaction(&parsed.transaction, parsed.note.as_deref());
    let _writing = state.book_writes.lock().await;
    refuse_closed(
        &accounts::get(&state.pool, portfolio_id, request.account_id)
            .await?
            .ok_or_else(ApiError::not_found)?,
    )?;
    check_book(state, portfolio_id, &parsed.transaction, None).await?;
    let id = transactions::create(&state.pool, new, user.id, state.clock.now()).await?;
    audit_change(state, user, access, "transaction.create", &parsed, Some(id)).await;
    let mut view = TransactionView::new(id, &parsed.transaction);
    view.note = parsed.note;
    Ok(view)
}

/// `PATCH /api/portfolios/{portfolio_id}/transactions/{transaction_id}`: replaces
/// every field of a stored row, after the whole book still reads.
pub async fn update(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
    PathParam((_, transaction_id)): PathParam<(i64, i64)>,
    JsonBody(request): JsonBody<CreateRequest>,
) -> ApiResult<Json<TransactionView>> {
    let view = update_in(&state, &session.user, &access.0, transaction_id, request).await?;
    Ok(Json(view))
}

/// Replaces the row for `user`; the route and the MCP write tool share it.
pub async fn update_in(
    state: &AppState,
    user: &User,
    access: &Access,
    transaction_id: i64,
    request: CreateRequest,
) -> ApiResult<TransactionView> {
    let portfolio_id = access.portfolio.id;
    let account = accounts::get(&state.pool, portfolio_id, request.account_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let parsed = parse_request(state, &account, &request, transaction_id).await?;
    let new = new_transaction(&parsed.transaction, parsed.note.as_deref());
    let _writing = state.book_writes.lock().await;
    refuse_closed(
        &accounts::get(&state.pool, portfolio_id, request.account_id)
            .await?
            .ok_or_else(ApiError::not_found)?,
    )?;
    let stored = transactions::list(&state.pool, portfolio_id).await?;
    let row = stored
        .iter()
        .find(|row| row.id == transaction_id)
        .ok_or_else(ApiError::not_found)?;
    let current = accounts::get(&state.pool, portfolio_id, row.account_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    refuse_closed(&current)?;
    check_book(
        state,
        portfolio_id,
        &parsed.transaction,
        Some(transaction_id),
    )
    .await?;
    if !transactions::update(
        &state.pool,
        portfolio_id,
        transaction_id,
        &new,
        state.clock.now(),
    )
    .await?
    {
        return Err(ApiError::not_found());
    }
    audit_change(
        state,
        user,
        access,
        "transaction.update",
        &parsed,
        Some(transaction_id),
    )
    .await;
    let mut view = TransactionView::new(transaction_id, &parsed.transaction);
    view.note = parsed.note;
    Ok(view)
}

/// Records one audit row about a stored transaction.
async fn audit_change(
    state: &AppState,
    user: &User,
    access: &Access,
    action: &str,
    parsed: &Parsed,
    transaction_id: Option<i64>,
) {
    let detail = serde_json::json!({
        "transaction_id": transaction_id,
        "account_id": parsed.transaction.account_id,
        "kind": parsed.transaction.kind.as_str(),
        "date": parsed.transaction.date.to_string(),
    })
    .to_string();
    record_audit(
        state,
        portfolios::entry(user, access, action, Some(&detail)),
    )
    .await;
}

/// `DELETE /api/portfolios/{portfolio_id}/transactions/{transaction_id}`
pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
    PathParam((_, transaction_id)): PathParam<(i64, i64)>,
) -> ApiResult<StatusCode> {
    let portfolio_id = access.0.portfolio.id;
    let _writing = state.book_writes.lock().await;
    let stored = transactions::list(&state.pool, portfolio_id).await?;
    let row = stored
        .iter()
        .find(|row| row.id == transaction_id)
        .ok_or_else(ApiError::not_found)?;
    let account = accounts::get(&state.pool, portfolio_id, row.account_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    refuse_closed(&account)?;
    let accounts = accounts::list(&state.pool, portfolio_id).await?;
    let states = engine_accounts(&accounts);
    let all = engine_transactions(&stored);
    engine::read(&states, &all)
        .map_err(|error| ApiError::internal(format!("the stored book is not valid: {error}")))?;
    let remaining: Vec<engine::Transaction> = all
        .into_iter()
        .filter(|row| row.id != transaction_id)
        .collect();
    if let Err(error) = engine::read(&states, &remaining) {
        return Err(ApiError::conflict(
            "would_break_book",
            format!("removing it would make the book invalid: {error}"),
        ));
    }
    transactions::delete(&state.pool, portfolio_id, transaction_id).await?;
    record_audit(
        &state,
        portfolios::entry(
            &session.user,
            &access.0,
            "transaction.delete",
            Some(&transaction_id.to_string()),
        ),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

/// A closed account takes no new row, no edit, and no deletion.
fn refuse_closed(account: &Account) -> ApiResult<()> {
    if account.closed_at.is_some() {
        return Err(ApiError::conflict(
            "account_closed",
            "the account is closed; reopen it to record or change transactions",
        ));
    }
    Ok(())
}
