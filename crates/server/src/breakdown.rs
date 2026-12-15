//! A fund's breakdown over HTTP: its region, sector, and currency weights and
//! its largest holdings, entered by hand until the automatic fetch lands.
//!
//! A breakdown lives on the instrument, like classification and the stand-in:
//! instruments are shared, so any signed-in user may set one, and every hand
//! write is audited. A fund with no breakdown reads as not broken down, and the
//! exposure map counts it whole in its asset class and region.

use std::collections::HashSet;

use axum::{Json, extract::State};
use rust_decimal::Decimal;
use saffron_core::performance::REGIONS;
use saffron_db::{
    audit,
    breakdown::{self, Dimension, Source, Weight},
    instruments,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::extract::CurrentUser,
    error::{ApiError, ApiResult},
    request::{JsonBody, PathParam},
    state::AppState,
    users::record_audit,
};

/// How far a dimension's weights may sit from 100 percent.
pub const SUM_TOLERANCE: Decimal = Decimal::from_parts(5, 0, 0, false, 1);
/// The longest a region, sector, currency, or holding name may be, in characters.
pub const MAX_KEY_CHARS: usize = 64;
/// The most weights one dimension accepts.
pub const MAX_ENTRIES: usize = 100;
/// The most holdings a breakdown keeps.
pub const MAX_HOLDINGS: usize = 20;

/// One weight as the API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeightView {
    /// The region, sector, currency, or holding name.
    pub key: String,
    /// Percent of the fund, as text so it keeps its decimals.
    pub weight: String,
}

/// One dimension's weights and where they came from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DimensionView {
    /// The weights, largest first.
    pub weights: Vec<WeightView>,
    /// Where they came from: `hand` or `ft`; absent when the list is empty.
    pub source: Option<String>,
    /// The day the source states, when it states one.
    pub as_of: Option<String>,
}

/// The answer to `GET /api/instruments/{id}/breakdown` and to a hand entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BreakdownView {
    /// The instrument the breakdown belongs to.
    pub instrument_id: i64,
    /// The instrument's name.
    pub name: String,
    /// The asset class a not-broken-down fund counts in.
    pub asset_class: String,
    /// The region a not-broken-down fund counts in.
    pub region: String,
    /// Region weights and their source.
    pub regions: DimensionView,
    /// Sector weights and their source.
    pub sectors: DimensionView,
    /// Currency weights and their source.
    pub currencies: DimensionView,
    /// The largest holdings and their source.
    pub holdings: DimensionView,
    /// True when the fund has no weights at all, so it counts in its asset
    /// class and region until data or a hand entry arrives.
    pub not_broken_down: bool,
}

/// Body of `PUT /api/instruments/{id}/breakdown`.
///
/// Each dimension is optional: an absent one keeps its stored weights, and an
/// empty list clears the stored weights of that dimension, whatever their
/// source.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BreakdownRequest {
    /// Region weights, which must sum to 100 percent.
    #[serde(default)]
    regions: Option<Vec<WeightInput>>,
    /// Sector weights, which must sum to 100 percent.
    #[serde(default)]
    sectors: Option<Vec<WeightInput>>,
    /// Currency weights, which must sum to 100 percent.
    #[serde(default)]
    currencies: Option<Vec<WeightInput>>,
    /// The largest holdings, a partial list with no sum rule.
    #[serde(default)]
    holdings: Option<Vec<WeightInput>>,
}

/// One weight as a hand entry sends it.
#[derive(Debug, Deserialize)]
struct WeightInput {
    key: String,
    /// A percent: a JSON number or a decimal string.
    weight: serde_json::Value,
}

/// `GET /api/instruments/{id}/breakdown`: the fund's weights, and whether it is
/// broken down at all.
pub async fn show(
    State(state): State<AppState>,
    CurrentUser(_session): CurrentUser,
    PathParam(id): PathParam<i64>,
) -> ApiResult<Json<BreakdownView>> {
    let instrument = instruments::get(&state.pool, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(Json(view(&state, instrument).await?))
}

/// `PUT /api/instruments/{id}/breakdown`: replaces the hand-entered weights of
/// each dimension the body names. A dimension whose weights do not sum to 100
/// percent within half a point is refused whole, so a partial write cannot
/// leave a fund half entered.
pub async fn enter(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    PathParam(id): PathParam<i64>,
    JsonBody(request): JsonBody<BreakdownRequest>,
) -> ApiResult<Json<BreakdownView>> {
    let instrument = instruments::get(&state.pool, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let (dimensions, weights) = read(request)?;
    breakdown::replace(&state.pool, id, &dimensions, &weights).await?;
    let view = view(&state, instrument).await?;
    let detail = serde_json::json!({
        "dimensions": dimensions.iter().map(|dimension| dimension.as_str()).collect::<Vec<_>>(),
        "weights": weights
            .iter()
            .map(|weight| serde_json::json!({
                "dimension": weight.dimension.as_str(),
                "key": weight.key,
                "weight": weight.weight.normalize().to_string(),
            }))
            .collect::<Vec<_>>(),
    })
    .to_string();
    let entry = audit::Entry {
        user_id: Some(session.user.id),
        action: "instrument.breakdown",
        target: Some(&view.name),
        detail: Some(&detail),
    };
    record_audit(&state, entry).await;
    Ok(Json(view))
}

/// The dimensions and hand weights a request names, validated.
fn read(request: BreakdownRequest) -> ApiResult<(Vec<Dimension>, Vec<Weight>)> {
    let mut dimensions = Vec::new();
    let mut weights = Vec::new();
    let lists = [
        (Dimension::Region, request.regions, true),
        (Dimension::Sector, request.sectors, true),
        (Dimension::Currency, request.currencies, true),
        (Dimension::Holding, request.holdings, false),
    ];
    for (dimension, list, must_sum) in lists {
        let Some(list) = list else { continue };
        dimensions.push(dimension);
        let cap = if dimension == Dimension::Holding {
            MAX_HOLDINGS
        } else {
            MAX_ENTRIES
        };
        if list.len() > cap {
            return Err(ApiError::bad_request(
                "too_many_weights",
                format!(
                    "the {} breakdown accepts at most {cap} weights",
                    dimension.as_str()
                ),
            ));
        }
        let mut seen: HashSet<String> = HashSet::new();
        for input in list {
            let key = input.key.trim().to_owned();
            validate_key(dimension, &key)?;
            if !seen.insert(key.to_lowercase()) {
                return Err(ApiError::bad_request(
                    "duplicate_key",
                    format!(
                        "{} appears twice in the {} breakdown",
                        key,
                        dimension.as_str()
                    ),
                ));
            }
            let weight = weight_of(&input.weight)?;
            weights.push(Weight {
                dimension,
                key,
                weight,
                source: Source::Hand,
                as_of: None,
            });
        }
        if must_sum && !seen.is_empty() {
            check_sum(dimension, &weights)?;
        }
    }
    Ok((dimensions, weights))
}

/// Refuses when the weights of `dimension` in `weights` do not sum to 100 within
/// [`SUM_TOLERANCE`].
fn check_sum(dimension: Dimension, weights: &[Weight]) -> ApiResult<()> {
    let sum: Decimal = weights
        .iter()
        .filter(|weight| weight.dimension == dimension)
        .map(|weight| weight.weight)
        .sum();
    let gap = (sum - Decimal::ONE_HUNDRED).abs();
    if gap > SUM_TOLERANCE {
        return Err(ApiError::bad_request(
            "weights_do_not_sum",
            format!(
                "the {} weights sum to {}, not 100 within {SUM_TOLERANCE}",
                dimension.as_str(),
                sum.normalize()
            ),
        ));
    }
    Ok(())
}

/// The name a dimension accepts.
fn validate_key(dimension: Dimension, key: &str) -> ApiResult<()> {
    if key.is_empty() || key.chars().count() > MAX_KEY_CHARS {
        return Err(ApiError::bad_request(
            "invalid_key",
            format!(
                "a {} name is 1 to {MAX_KEY_CHARS} characters",
                dimension.as_str()
            ),
        ));
    }
    if dimension == Dimension::Region && !REGIONS.contains(&key) {
        return Err(ApiError::bad_request(
            "unknown_region",
            format!("{key} is not one of {}", REGIONS.join(", ")),
        ));
    }
    if dimension == Dimension::Currency
        && !(key.len() == 3 && key.chars().all(|character| character.is_ascii_uppercase()))
    {
        return Err(ApiError::bad_request(
            "invalid_currency",
            "a currency code is three uppercase letters",
        ));
    }
    Ok(())
}

/// A weight from a JSON number or a decimal string, above zero and at most 100.
fn weight_of(value: &serde_json::Value) -> ApiResult<Decimal> {
    let text = match value {
        serde_json::Value::Number(number) => number.to_string(),
        serde_json::Value::String(text) => text.trim().to_owned(),
        _ => String::new(),
    };
    let weight = text
        .parse::<Decimal>()
        .map_err(|_| ApiError::bad_request("invalid_weight", "a weight is a number"))?;
    if weight <= Decimal::ZERO || weight > Decimal::ONE_HUNDRED {
        return Err(ApiError::bad_request(
            "invalid_weight",
            "a weight is above 0 and at most 100",
        ));
    }
    Ok(weight)
}

/// The stored breakdown of `instrument`, as the API shows it.
async fn view(state: &AppState, instrument: instruments::Instrument) -> ApiResult<BreakdownView> {
    let asset_class = crate::instruments::asset_class_of(&instrument);
    let region = crate::instruments::region_of(&instrument);
    let weights = breakdown::of(&state.pool, instrument.id).await?;
    let mut view = BreakdownView {
        instrument_id: instrument.id,
        name: instrument.name.clone(),
        asset_class,
        region,
        regions: DimensionView::default(),
        sectors: DimensionView::default(),
        currencies: DimensionView::default(),
        holdings: DimensionView::default(),
        not_broken_down: weights.is_empty(),
    };
    for weight in weights {
        let dimension = match weight.dimension {
            Dimension::Region => &mut view.regions,
            Dimension::Sector => &mut view.sectors,
            Dimension::Currency => &mut view.currencies,
            Dimension::Holding => &mut view.holdings,
        };
        dimension
            .source
            .get_or_insert_with(|| weight.source.as_str().to_owned());
        if dimension.as_of.is_none() {
            dimension.as_of.clone_from(&weight.as_of);
        }
        dimension.weights.push(WeightView {
            key: weight.key,
            weight: weight.weight.normalize().to_string(),
        });
    }
    Ok(view)
}
