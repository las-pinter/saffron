//! The read tools: the figures each one computes for a caller who may read.

use axum::http::StatusCode;
use saffron_db::portfolios;
use serde_json::{Value, json};

use crate::{
    book::holdings,
    error::{ApiError, ApiResult},
    news::read,
    performance, positions, prices,
    state::AppState,
};

use super::{ReadRunner, integer, to_value};

/// The news tool's default page and its cap, distinct from the endpoint's.
const NEWS_LIMIT: i64 = 20;
const NEWS_LIMIT_MAX: i64 = 50;

/// The figures a read tool answers with.
pub(super) async fn run(
    state: &AppState,
    user_id: i64,
    runner: ReadRunner,
    input: &Value,
) -> ApiResult<Value> {
    match runner {
        ReadRunner::Summary => {
            let portfolio = readable_portfolio(state, user_id, input).await?;
            let view = positions::view(state, &portfolio).await?;
            Ok(json!({
                "base_currency": view.base_currency,
                "valuation_day": view.as_of,
                "total": view.total,
                "unpriced_instruments": view.unpriced_instruments,
                "unpriced_currencies": view.unpriced_currencies,
            }))
        }
        ReadRunner::Holdings => {
            let portfolio = readable_portfolio(state, user_id, input).await?;
            to_value(holdings::load(state, portfolio.id).await?)
        }
        ReadRunner::Performance => {
            let portfolio = readable_portfolio(state, user_id, input).await?;
            let view = performance::report_view(
                state,
                &portfolio,
                optional_text(input, "from"),
                optional_text(input, "to"),
            )
            .await?;
            to_value(view)
        }
        ReadRunner::Lots => {
            let portfolio = readable_portfolio(state, user_id, input).await?;
            let instrument_id = integer(input, "instrument_id")?;
            let accounts = holdings::load(state, portfolio.id).await?;
            let mut rows = Vec::new();
            for account in accounts {
                for holding in account.holdings {
                    if holding.instrument_id == instrument_id {
                        rows.push(json!({
                            "account_id": account.account_id,
                            "currency": account.currency,
                            "quantity": holding.quantity,
                            "cost_basis": holding.cost_basis,
                            "average_cost": holding.average_cost,
                            "lots": holding.lots,
                        }));
                    }
                }
            }
            Ok(json!({ "instrument_id": instrument_id, "accounts": rows }))
        }
        ReadRunner::Prices => {
            let instrument_id = integer(input, "instrument_id")?;
            let points =
                prices::history_for(state, instrument_id, optional_text(input, "from")).await?;
            Ok(json!({ "instrument_id": instrument_id, "points": points }))
        }
        ReadRunner::News => {
            let portfolio = readable_portfolio(state, user_id, input).await?;
            let limit = optional_integer(input, "limit")
                .unwrap_or(NEWS_LIMIT)
                .clamp(1, NEWS_LIMIT_MAX);
            let items = read::for_portfolio(state, portfolio.id, limit, None).await?;
            Ok(json!({ "items": items }))
        }
    }
}

/// The portfolio of the call, if the caller may read it.
async fn readable_portfolio(
    state: &AppState,
    user_id: i64,
    input: &Value,
) -> ApiResult<portfolios::Portfolio> {
    let portfolio_id = integer(input, "portfolio_id")?;
    portfolios::access(&state.pool, user_id, portfolio_id)
        .await?
        .map(|access| access.portfolio)
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found", "no such portfolio"))
}

/// An optional text of a validated input.
fn optional_text<'a>(input: &'a Value, name: &str) -> Option<&'a str> {
    input.get(name).and_then(Value::as_str)
}

/// An optional integer of a validated input.
fn optional_integer(input: &Value, name: &str) -> Option<i64> {
    input.get(name).and_then(Value::as_i64)
}
