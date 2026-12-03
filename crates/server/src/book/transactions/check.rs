//! The whole-book check in front of a write: the stored book reads, and the
//! book still reads with the edit in place.

use saffron_core::book as engine;
use saffron_db::{accounts, transactions};

use crate::{
    error::{ApiError, ApiResult},
    state::AppState,
};

use super::super::{engine_accounts, engine_transactions};

/// Reads the whole portfolio with `candidate` added, or in place of the row
/// `replacing`, and refuses it when the result is not a valid book.
pub(super) async fn check_book(
    state: &AppState,
    portfolio_id: i64,
    candidate: &engine::Transaction,
    replacing: Option<i64>,
) -> ApiResult<()> {
    let accounts = accounts::list(&state.pool, portfolio_id).await?;
    let stored = transactions::list(&state.pool, portfolio_id).await?;
    let states = engine_accounts(&accounts);
    let existing = engine_transactions(&stored);
    engine::read(&states, &existing)
        .map_err(|error| ApiError::internal(format!("the stored book is not valid: {error}")))?;
    let all = if let Some(id) = replacing {
        existing
            .into_iter()
            .map(|row| if row.id == id { candidate.clone() } else { row })
            .collect()
    } else {
        let mut all = existing;
        all.push(candidate.clone());
        all
    };
    engine::read(&states, &all).map_err(|error| book_error(error, candidate.id))?;
    Ok(())
}

/// Turns a refusal of the edited transaction into a client error. A stored row can
/// only fail after the candidate lands, because the stored book was read without it
/// first; a backdated write can reorder it out of validity, which is the client's
/// conflict, not a corrupt book.
fn book_error(error: engine::BookError, candidate: i64) -> ApiError {
    match error {
        engine::BookError::Oversold {
            transaction,
            instrument,
            wanted,
            held,
        } if transaction == candidate => ApiError::conflict(
            "oversold",
            format!(
                "the sale asks for {wanted} units of instrument {instrument}, but only {held} are held"
            ),
        ),
        engine::BookError::TransferCurrency { transaction } if transaction == candidate => {
            ApiError::bad_request("transfer_currency", "a transfer must stay in one currency")
        }
        engine::BookError::Invalid {
            transaction,
            reason,
        } if transaction == candidate => ApiError::bad_request("invalid_transaction", reason),
        other => ApiError::conflict(
            "would_break_book",
            format!("the write would make a stored transaction invalid: {other}"),
        ),
    }
}
