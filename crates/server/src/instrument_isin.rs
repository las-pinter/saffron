//! Adding the ISIN of a fund that was stored without one.
//!
//! The OP and FT price fallbacks find a fund by its ISIN, so a fund added by
//! name or symbol has no price source beyond Yahoo until its ISIN is known. The
//! ISIN is looked up where those fallbacks would look, so a saved one is known
//! to lead to a price in the fund's own currency.

use axum::{Json, extract::State, http::StatusCode};
use saffron_core::instrument::{InstrumentKind, Isin};
use saffron_db::{
    audit,
    instruments::{self, Instrument},
    is_unique_violation,
};
use saffron_market::{MarketError, ft, op};
use serde::{Deserialize, Serialize};

use crate::{
    auth::extract::CurrentUser,
    error::{ApiError, ApiResult},
    instruments::{InstrumentView, validate_isin, view},
    request::{JsonBody, PathParam, QueryParam},
    settings::{ft_fallback, op_funds},
    state::AppState,
    users::record_audit,
};

/// The ISIN a caller asks about or saves: the query of the check, and the body
/// of the save.
#[derive(Debug, Deserialize)]
pub struct IsinRequest {
    isin: String,
}

/// The fund a provider lists under an ISIN, for the user to confirm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IsinMatch {
    /// The ISIN, in upper case.
    pub isin: String,
    /// The fund's name as the provider writes it.
    pub name: String,
    /// The provider that lists it: `op` or `ft`.
    pub provider: String,
}

/// `GET /api/instruments/{id}/isin?isin=`: names the fund listed under `isin`,
/// and stores nothing.
pub async fn check(
    State(state): State<AppState>,
    _: CurrentUser,
    PathParam(id): PathParam<i64>,
    QueryParam(query): QueryParam<IsinRequest>,
) -> ApiResult<Json<IsinMatch>> {
    let (_, found) = resolve(&state, id, &query.isin).await?;
    Ok(Json(found))
}

/// `PUT /api/instruments/{id}/isin`: saves the ISIN of a fund that has none. The
/// lookup runs again here, so a save never rests on what the client checked.
///
/// Instruments are shared, so any signed-in user may set one, as with
/// classification; every call is audited.
pub async fn save(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    PathParam(id): PathParam<i64>,
    JsonBody(request): JsonBody<IsinRequest>,
) -> ApiResult<Json<InstrumentView>> {
    let (instrument, found) = resolve(&state, id, &request.isin).await?;
    let saved = instruments::set_missing_isin(&state.pool, id, &found.isin)
        .await
        .map_err(|error| {
            if is_unique_violation(&error) {
                taken()
            } else {
                error.into()
            }
        })?;
    if !saved {
        return Err(already_known());
    }
    let detail = serde_json::json!({ "isin": found.isin, "provider": found.provider }).to_string();
    let entry = audit::Entry {
        user_id: Some(session.user.id),
        action: "instrument.isin",
        target: Some(&instrument.name),
        detail: Some(&detail),
    };
    record_audit(&state, entry).await;
    let instrument = instruments::get(&state.pool, id)
        .await?
        .ok_or_else(|| ApiError::internal("a stored instrument cannot be read back"))?;
    Ok(Json(view(&state, instrument).await?))
}

/// The stored fund `id` and what a provider lists under `raw`, when the fund may
/// take that ISIN.
async fn resolve(state: &AppState, id: i64, raw: &str) -> ApiResult<(Instrument, IsinMatch)> {
    let instrument = instruments::get(&state.pool, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if instrument.kind != InstrumentKind::Fund {
        return Err(ApiError::bad_request(
            "not_a_fund",
            "only a fund takes an ISIN here",
        ));
    }
    if instrument.isin.is_some() {
        return Err(already_known());
    }
    let isin = validate_isin(raw)?;
    if instruments::id_by_isin(&state.pool, isin.as_str())
        .await?
        .is_some()
    {
        return Err(taken());
    }
    let (found, currency) = find(state, &isin).await?;
    if currency != instrument.currency {
        return Err(ApiError::bad_request(
            "currency_mismatch",
            format!(
                "{} is priced in {currency}, and this fund in {}",
                found.name, instrument.currency
            ),
        ));
    }
    Ok((instrument, found))
}

/// The fund under `isin` and its currency, from OP's list and then FT, each only
/// while its switch is on.
async fn find(state: &AppState, isin: &Isin) -> ApiResult<(IsinMatch, String)> {
    let (op_on, ft_on) = (op_funds(state).await?, ft_fallback(state).await?);
    if !op_on && !ft_on {
        return Err(ApiError::conflict(
            "fund_sources_off",
            "OP fund data and FT markets are both off in the settings, so an ISIN cannot be checked",
        ));
    }
    let matched = |name: &str, provider: &str| IsinMatch {
        isin: isin.as_str().to_owned(),
        name: name.to_owned(),
        provider: provider.to_owned(),
    };
    let mut unreachable = false;
    if op_on {
        match state.op_list.funds(state).await {
            Some(funds) => {
                if let Some(fund) = funds.iter().find(|fund| fund.isin == isin.as_str()) {
                    return Ok((matched(&fund.name, op::PROVIDER), op::CURRENCY.to_owned()));
                }
            }
            None => unreachable = true,
        }
    }
    if ft_on {
        match state.market.ft.find_fund(isin).await {
            Ok(fund) => return Ok((matched(&fund.name, ft::PROVIDER), fund.currency)),
            Err(MarketError::NotFound) => {}
            Err(error) => {
                tracing::warn!(%error, isin = %isin, "FT search failed");
                unreachable = true;
            }
        }
    }
    if unreachable {
        return Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "provider_unavailable",
            "a fund source cannot be reached now; try again later",
        ));
    }
    Err(ApiError::bad_request(
        "unknown_isin",
        if ft_on {
            "no fund source lists this ISIN"
        } else {
            "OP does not list this ISIN, and FT markets is off in the settings"
        },
    ))
}

fn already_known() -> ApiError {
    ApiError::conflict("isin_known", "this instrument already has an ISIN")
}

fn taken() -> ApiError {
    ApiError::conflict("isin_taken", "an instrument with this ISIN already exists")
}
