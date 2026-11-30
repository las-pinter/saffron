//! The installation-wide universe: what the discovery scan looks at, and each
//! instrument's total expense ratio.

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, patch},
};
use rust_decimal::Decimal;
use saffron_db::{audit, decimal, discovery as store, instruments, time};
use serde::{Deserialize, Deserializer, Serialize};

use crate::{
    auth::extract::{AdminUser, CurrentUser},
    error::{ApiError, ApiResult},
    request::{JsonBody, PathParam},
    state::AppState,
    users::record_audit,
};

/// The universe routes, mounted at the API root.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/universe", get(show).post(add))
        .route("/universe/{instrument_id}", patch(fee).delete(remove))
}

/// One universe instrument as the API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UniverseItemView {
    /// The instrument.
    pub instrument_id: i64,
    /// Its name.
    pub name: String,
    /// Its kind, as stored.
    pub kind: String,
    /// Its ISIN, when known.
    pub isin: Option<String>,
    /// The currency its prices are quoted in.
    pub currency: String,
    /// Its primary listing's symbol.
    pub symbol: Option<String>,
    /// Its asset class, stored or derived.
    pub asset_class: String,
    /// Its region, stored or derived.
    pub region: String,
    /// The total expense ratio in percent, when known.
    pub fee_percent: Option<String>,
    /// The six-month return in percent, when it is scanned.
    pub return_6m: Option<String>,
    /// The worst drawdown inside the window, in percent.
    pub drawdown: Option<String>,
    /// The day the scan figures come from.
    pub as_of: Option<String>,
    /// When the scan ran, as RFC 3339 UTC.
    pub checked_at: Option<String>,
}

impl UniverseItemView {
    fn of(row: store::UniverseRow) -> Self {
        let (asset_class, region) = super::view::classification(&row);
        let scan = row.scan;
        Self {
            instrument_id: row.instrument_id,
            name: row.name,
            kind: row.kind,
            isin: row.isin,
            currency: row.currency,
            symbol: row.symbol,
            asset_class,
            region,
            fee_percent: row.fee_percent,
            return_6m: scan.as_ref().map(|scan| scan.return_6m.clone()),
            drawdown: scan.as_ref().map(|scan| scan.drawdown.clone()),
            as_of: scan.as_ref().map(|scan| scan.as_of.clone()),
            checked_at: scan.map(|scan| scan.checked_at),
        }
    }
}

/// `GET /api/universe`: the whole universe with its newest scan.
async fn show(
    State(state): State<AppState>,
    _: CurrentUser,
) -> ApiResult<Json<Vec<UniverseItemView>>> {
    Ok(Json(
        store::universe(&state.pool)
            .await?
            .into_iter()
            .map(UniverseItemView::of)
            .collect(),
    ))
}

/// Body of `POST /api/universe`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddRequest {
    instrument_id: i64,
    /// The total expense ratio in percent, when known.
    #[serde(default)]
    fee_percent: Option<String>,
}

/// `POST /api/universe`: adds an instrument to the universe; an instrument that
/// is already there keeps its fee and answers 200 instead of 201.
async fn add(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    JsonBody(request): JsonBody<AddRequest>,
) -> ApiResult<(StatusCode, Json<UniverseItemView>)> {
    let fee = request
        .fee_percent
        .map(|text| check_fee(&text))
        .transpose()?;
    let instrument = instruments::get(&state.pool, request.instrument_id)
        .await?
        .ok_or_else(|| ApiError::bad_request("unknown_instrument", "no instrument has that id"))?;
    let inserted = store::universe_add(
        &state.pool,
        instrument.id,
        fee.as_deref(),
        &time::to_text(state.clock.now()),
    )
    .await?;
    if inserted {
        let entry = audit::Entry {
            user_id: Some(admin.user.id),
            action: "universe.add",
            target: Some(&instrument.name),
            detail: None,
        };
        record_audit(&state, entry).await;
    }
    let row = one(&state, instrument.id).await?;
    Ok((
        if inserted {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(row),
    ))
}

/// Body of `PATCH /api/universe/{instrument_id}`: `fee_percent` sets the fee and
/// `null` clears it; a body without the field is refused, so an accidental empty
/// patch cannot erase a stored figure.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeePatch {
    #[expect(
        clippy::option_option,
        reason = "the outer option is `absent`, the inner is `null`, which clears"
    )]
    #[serde(default, deserialize_with = "present")]
    fee_percent: Option<Option<String>>,
}

/// Marks a field as present, so `null` (clear) is told apart from absent.
#[expect(
    clippy::option_option,
    reason = "the outer option is `absent`, the inner is `null`, which clears"
)]
fn present<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

/// `PATCH /api/universe/{instrument_id}`
async fn fee(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    PathParam(instrument_id): PathParam<i64>,
    JsonBody(patch): JsonBody<FeePatch>,
) -> ApiResult<Json<UniverseItemView>> {
    let Some(fee) = patch.fee_percent else {
        return Err(ApiError::bad_request(
            "invalid_fee",
            "send `fee_percent` to set a fee, or `null` to clear it",
        ));
    };
    let fee = fee.map(|text| check_fee(&text)).transpose()?;
    if !store::set_fee(&state.pool, instrument_id, fee.as_deref()).await? {
        return Err(ApiError::not_found());
    }
    let detail = serde_json::json!({ "fee_percent": fee }).to_string();
    let entry = audit::Entry {
        user_id: Some(admin.user.id),
        action: "universe.fee",
        target: Some(&instrument_id.to_string()),
        detail: Some(&detail),
    };
    record_audit(&state, entry).await;
    Ok(Json(one(&state, instrument_id).await?))
}

/// `DELETE /api/universe/{instrument_id}`
async fn remove(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    PathParam(instrument_id): PathParam<i64>,
) -> ApiResult<StatusCode> {
    if !store::universe_remove(&state.pool, instrument_id).await? {
        return Err(ApiError::not_found());
    }
    let detail = serde_json::json!({ "instrument_id": instrument_id }).to_string();
    let entry = audit::Entry {
        user_id: Some(admin.user.id),
        action: "universe.remove",
        target: None,
        detail: Some(&detail),
    };
    record_audit(&state, entry).await;
    Ok(StatusCode::NO_CONTENT)
}

/// The universe item of `instrument_id`.
async fn one(state: &AppState, instrument_id: i64) -> ApiResult<UniverseItemView> {
    let mut rows = store::rows(&state.pool, &[instrument_id]).await?;
    rows.pop()
        .map(UniverseItemView::of)
        .ok_or_else(|| ApiError::internal("the stored universe item cannot be read back"))
}

/// A fee percent between zero and one hundred, as stored text.
fn check_fee(text: &str) -> ApiResult<String> {
    let fee = decimal::from_text(text.trim())
        .map_err(|_| ApiError::bad_request("invalid_fee", "the fee is a percent such as 0.20"))?;
    if fee.is_sign_negative() || fee > Decimal::from(100) {
        return Err(ApiError::bad_request(
            "invalid_fee",
            "the fee is between 0 and 100 percent",
        ));
    }
    Ok(decimal::to_text(fee))
}
