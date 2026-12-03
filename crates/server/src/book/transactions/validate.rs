//! A transaction request's field checks: the kind, the date, the amounts, the
//! note, and what an equity savings account takes.

use jiff::civil::Date;
use rust_decimal::Decimal;
use saffron_core::book as engine;
use saffron_db::{accounts::Account, decimal, instruments, transactions::NewTransaction};

use crate::{
    error::{ApiError, ApiResult},
    portfolios,
    state::AppState,
};

use super::{CreateRequest, MAX_NOTE_CHARS, refuse_closed};

/// The id the engine sees for a transaction that is not stored yet. It sorts after
/// every stored row, as the new row will once inserted.
pub(super) const CANDIDATE: i64 = i64::MAX;
/// A transaction request that passed the field checks, as the engine reads it.
pub(super) struct Parsed {
    pub(super) transaction: engine::Transaction,
    pub(super) note: Option<String>,
}

/// Validates `request` against `account` into a candidate with `id`.
pub(super) async fn parse_request(
    state: &AppState,
    account: &Account,
    request: &CreateRequest,
    id: i64,
) -> ApiResult<Parsed> {
    refuse_closed(account)?;
    let kind = engine::Kind::parse(request.kind.trim())
        .ok_or_else(|| ApiError::bad_request("invalid_kind", "unknown transaction kind"))?;
    if account.kind == engine::AccountKind::EquitySavings
        && matches!(kind, engine::Kind::TransferIn | engine::Kind::TransferOut)
    {
        return Err(ApiError::bad_request(
            "invalid_transaction",
            "an equity savings account takes only cash, never units",
        ));
    }
    if let Some(instrument_id) = request.instrument_id
        && instruments::get(&state.pool, instrument_id)
            .await?
            .is_none()
    {
        return Err(ApiError::bad_request(
            "unknown_instrument",
            "the instrument does not exist",
        ));
    }
    let date: Date = request
        .date
        .trim()
        .parse()
        .map_err(|_| ApiError::bad_request("invalid_date", "date is YYYY-MM-DD"))?;
    let quantity = decimal_of("quantity", request.quantity.as_deref())?;
    let price = decimal_of("price", request.price.as_deref())?;
    let amount = decimal_of("amount", request.amount.as_deref())?;
    let fee = decimal_of("fee", request.fee.as_deref())?.unwrap_or(Decimal::ZERO);
    let fx_rate = decimal_of("fx_rate", request.fx_rate.as_deref())?;
    let currency = match request.currency.as_deref() {
        Some(code) => portfolios::validate_currency(code)?,
        None => account.currency.clone(),
    };
    let note = note_of(request.note.as_deref())?;
    Ok(Parsed {
        transaction: engine::Transaction {
            id,
            account_id: account.id,
            instrument_id: request.instrument_id,
            kind,
            date,
            quantity,
            price,
            amount,
            fee,
            currency,
            fx_rate,
        },
        note: note.map(str::to_owned),
    })
}

/// The stored form of a parsed transaction.
pub(super) fn new_transaction<'a>(
    transaction: &'a engine::Transaction,
    note: Option<&'a str>,
) -> NewTransaction<'a> {
    NewTransaction {
        account_id: transaction.account_id,
        instrument_id: transaction.instrument_id,
        kind: transaction.kind,
        date: transaction.date,
        quantity: transaction.quantity,
        price: transaction.price,
        amount: transaction.amount,
        fee: transaction.fee,
        currency: &transaction.currency,
        fx_rate: transaction.fx_rate,
        note,
    }
}

fn decimal_of(name: &str, text: Option<&str>) -> ApiResult<Option<Decimal>> {
    let Some(text) = text else {
        return Ok(None);
    };
    decimal::from_text(text.trim())
        .map(Some)
        .map_err(|_| ApiError::bad_request("invalid_decimal", format!("{name} is not a decimal")))
}

fn note_of(raw: Option<&str>) -> ApiResult<Option<&str>> {
    let Some(note) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if note.chars().count() > MAX_NOTE_CHARS {
        return Err(ApiError::bad_request(
            "invalid_note",
            format!("a note has at most {MAX_NOTE_CHARS} characters"),
        ));
    }
    Ok(Some(note))
}
