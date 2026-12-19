//! Instruments: finding a listing at a price provider and adding it to Saffron.
//! Instruments are shared by every user, so any signed-in user may look one up
//! and add it.

use axum::{Json, extract::State, http::StatusCode};
use saffron_core::{
    instrument::{InstrumentKind, Isin},
    performance::{ASSET_CLASSES, REGIONS},
};
use saffron_db::{
    audit, instruments,
    instruments::{Instrument, NewInstrument, NewListing},
    is_unique_violation,
};
use saffron_market::{Listing, MarketError, op, yahoo};
use serde::{Deserialize, Serialize};

use crate::{
    auth::extract::CurrentUser,
    error::{ApiError, ApiResult},
    performance,
    request::{JsonBody, PathParam, QueryParam},
    state::AppState,
    users::record_audit,
};

/// Longest lookup text, in characters.
pub const MAX_QUERY_CHARS: usize = 100;
/// Longest provider symbol, in characters.
pub const MAX_SYMBOL_CHARS: usize = 32;
/// Longest instrument name a manual create accepts, in characters.
pub const MAX_NAME_CHARS: usize = 120;
/// How many OP funds one lookup answers.
pub const MAX_OP_HITS: usize = 8;
/// The provider name for an instrument a user adds by hand.
pub const MANUAL_PROVIDER: &str = "manual";

/// Query of `GET /api/instruments/lookup`.
#[derive(Debug, Deserialize)]
pub struct LookupQuery {
    q: String,
}

/// The answer to a lookup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookupView {
    /// The query read as an ISIN, when it is one; pass it on when adding a result.
    pub isin: Option<String>,
    /// Listings that match, best first.
    pub results: Vec<LookupHit>,
}

/// One listing found by a lookup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookupHit {
    /// The provider, such as `yahoo`.
    pub provider: String,
    /// The provider's symbol.
    pub symbol: String,
    /// The instrument's name.
    pub name: String,
    /// `stock`, `etf`, `fund`, `bond`, `crypto`, or `other`.
    pub kind: String,
    /// The exchange as the provider shows it.
    pub exchange: Option<String>,
    /// The instrument, when Saffron already has this listing.
    pub instrument_id: Option<i64>,
}

/// Body of `POST /api/instruments`.
#[derive(Debug, Deserialize)]
pub struct CreateRequest {
    /// The provider's symbol; a manual create names the instrument instead.
    #[serde(default)]
    symbol: Option<String>,
    #[serde(default)]
    isin: Option<String>,
    /// The provider the listing comes from: `yahoo` (the default), `op`, or
    /// `manual`.
    #[serde(default)]
    provider: Option<String>,
    /// A manual instrument's name.
    #[serde(default)]
    name: Option<String>,
    /// A manual instrument's ISO 4217 currency.
    #[serde(default)]
    currency: Option<String>,
    /// A manual instrument's kind; `fund` when absent.
    #[serde(default)]
    kind: Option<String>,
}

/// An instrument as the API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentView {
    /// Row id.
    pub id: i64,
    /// `stock`, `etf`, `fund`, `bond`, `crypto`, or `other`.
    pub kind: String,
    /// Its name.
    pub name: String,
    /// Its ISIN, when known.
    pub isin: Option<String>,
    /// The ISO 4217 currency it is valued in.
    pub currency: String,
    /// Its asset class, stored or derived from its kind.
    pub asset_class: String,
    /// Its region, stored or derived from its primary listing.
    pub region: String,
    /// Its stand-in index for odds, when one applies.
    pub stand_in: Option<StandInView>,
    /// When it was added.
    pub created_at: String,
    /// Where providers list it, primary first.
    pub listings: Vec<ListingView>,
    /// Its latest price; `None` until one is known.
    #[serde(default)]
    pub latest_price: Option<crate::prices::PriceView>,
}

/// The index that fills an instrument's odds when its own history is shorter
/// than the horizon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandInView {
    /// The Yahoo symbol of the index or fund.
    pub symbol: String,
    /// Whether a person chose it; otherwise it is the default for the class
    /// and region.
    pub chosen: bool,
}

/// A listing as the API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListingView {
    /// The provider.
    pub provider: String,
    /// The provider's symbol.
    pub symbol: String,
    /// The exchange as the provider shows it.
    pub exchange: Option<String>,
    /// The currency the provider quotes prices in.
    pub currency: String,
    /// Whether prices come from this listing first.
    pub is_primary: bool,
}

/// `instrument` as the API shows it, with its latest price.
pub async fn view(state: &AppState, instrument: Instrument) -> ApiResult<InstrumentView> {
    let latest_price = crate::prices::latest_view(state, &instrument).await?;
    Ok(InstrumentView {
        latest_price,
        ..InstrumentView::from(instrument)
    })
}

/// The instrument's asset class: the stored one, else its kind's default.
#[must_use]
pub fn asset_class_of(instrument: &Instrument) -> String {
    instrument
        .asset_class
        .clone()
        .unwrap_or_else(|| performance::default_asset_class(instrument.kind).to_owned())
}

/// The instrument's primary listing symbol, when it has a listing.
#[must_use]
pub fn primary_symbol(instrument: &Instrument) -> Option<&str> {
    instrument
        .listings
        .iter()
        .find(|listing| listing.is_primary)
        .or_else(|| instrument.listings.first())
        .map(|listing| listing.symbol.as_str())
}

/// The instrument's region: the stored one, else its primary symbol's seed.
#[must_use]
pub fn region_of(instrument: &Instrument) -> String {
    instrument
        .region
        .clone()
        .unwrap_or_else(|| performance::default_region(primary_symbol(instrument)).to_owned())
}

/// The stand-in that applies: the chosen symbol, else the default for the
/// instrument's asset class and region.
#[must_use]
pub fn stand_in_of(instrument: &Instrument) -> Option<StandInView> {
    let symbol = instrument.stand_in.as_deref().or_else(|| {
        saffron_core::stand_in::default_for(&asset_class_of(instrument), &region_of(instrument))
    })?;
    Some(StandInView {
        symbol: symbol.to_owned(),
        chosen: instrument.stand_in.is_some(),
    })
}

impl From<Instrument> for InstrumentView {
    fn from(instrument: Instrument) -> Self {
        let asset_class = asset_class_of(&instrument);
        let region = region_of(&instrument);
        let stand_in = stand_in_of(&instrument);
        Self {
            latest_price: None,
            id: instrument.id,
            kind: instrument.kind.as_str().to_owned(),
            name: instrument.name,
            isin: instrument.isin,
            currency: instrument.currency,
            asset_class,
            region,
            stand_in,
            created_at: instrument.created_at,
            listings: instrument
                .listings
                .into_iter()
                .map(|listing| ListingView {
                    provider: listing.provider,
                    symbol: listing.symbol,
                    exchange: listing.exchange,
                    currency: listing.currency,
                    is_primary: listing.is_primary,
                })
                .collect(),
        }
    }
}

/// `GET /api/instruments/lookup?q=`: listings matching an ISIN, a symbol, or a
/// name. Yahoo is asked first; when it answers nothing or fails and the OP
/// switch is on, OP's public fund list is searched by ISIN or name. A Yahoo
/// failure still answers its error when OP finds nothing.
pub async fn lookup(
    State(state): State<AppState>,
    _: CurrentUser,
    QueryParam(query): QueryParam<LookupQuery>,
) -> ApiResult<Json<LookupView>> {
    let text = validate_query(&query.q)?;
    let (hits, failure): (Vec<saffron_market::SearchHit>, Option<MarketError>) =
        match state.market.yahoo.search(text).await {
            Ok(hits) => (hits, None),
            Err(MarketError::NotFound) => (Vec::new(), None),
            Err(error) => {
                tracing::warn!(%error, "the Yahoo lookup failed; asking OP");
                (Vec::new(), Some(error))
            }
        };
    let symbols: Vec<&str> = hits.iter().map(|hit| hit.symbol.as_str()).collect();
    let known = instruments::known_symbols(&state.pool, yahoo::PROVIDER, &symbols).await?;
    let mut results: Vec<LookupHit> = hits
        .into_iter()
        .map(|hit| LookupHit {
            instrument_id: known
                .iter()
                .find(|(symbol, _)| *symbol == hit.symbol)
                .map(|(_, id)| *id),
            provider: yahoo::PROVIDER.to_owned(),
            kind: hit.kind.as_str().to_owned(),
            symbol: hit.symbol,
            name: hit.name,
            exchange: hit.exchange,
        })
        .collect();
    // Yahoo first, then OP's public list when Yahoo found nothing.
    if results.is_empty() && crate::settings::op_funds(&state).await? {
        results = op_hits(&state, text).await?;
    }
    // An empty answer from a failed Yahoo still says the provider failed.
    if results.is_empty()
        && let Some(error) = failure
    {
        return Err(provider_failure(&error));
    }
    Ok(Json(LookupView {
        isin: Isin::parse(text).map(|isin| isin.as_str().to_owned()),
        results,
    }))
}

/// The OP funds matching `text`: an ISIN exactly, or part of the name. A
/// failed OP read answers no hits, so a lookup still answers when OP does not.
async fn op_hits(state: &AppState, text: &str) -> ApiResult<Vec<LookupHit>> {
    let Some(funds) = state.op_list.funds(state).await else {
        return Ok(Vec::new());
    };
    let isin = Isin::parse(text);
    let needle = text.to_lowercase();
    let hits: Vec<&op::OpFund> = funds
        .iter()
        .filter(|fund| match &isin {
            Some(isin) => fund.isin == isin.as_str(),
            None => fund.name.to_lowercase().contains(&needle),
        })
        .take(MAX_OP_HITS)
        .collect();
    let symbols: Vec<&str> = hits.iter().map(|fund| fund.isin.as_str()).collect();
    let known = instruments::known_symbols(&state.pool, op::PROVIDER, &symbols).await?;
    Ok(hits
        .into_iter()
        .map(|fund| LookupHit {
            instrument_id: known
                .iter()
                .find(|(symbol, _)| *symbol == fund.isin)
                .map(|(_, id)| *id),
            provider: op::PROVIDER.to_owned(),
            kind: "fund".to_owned(),
            symbol: fund.isin.clone(),
            name: fund.name.clone(),
            exchange: None,
        })
        .collect())
}

/// `POST /api/instruments`: adds the listing `symbol` from `provider`, Yahoo
/// unless the body names `op` or `manual`. Answers 201 with a new instrument;
/// 200 when the listing is already known, or when `isin` names an instrument
/// Saffron has, which then gains the listing. Each listing keeps the currency
/// it is quoted in, so a listing may differ from its instrument's currency. For
/// a listing Saffron already has, `isin` is ignored: the stored instrument is
/// returned as it is. A `manual` body names `name`, `currency`, and `kind`
/// instead, and stores an instrument with no provider listing.
pub async fn create(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    JsonBody(request): JsonBody<CreateRequest>,
) -> ApiResult<(StatusCode, Json<InstrumentView>)> {
    let isin = request.isin.as_deref().map(validate_isin).transpose()?;
    let provider = request
        .provider
        .as_deref()
        .map(|name| name.trim().to_ascii_lowercase());
    let provider = provider.as_deref().unwrap_or(yahoo::PROVIDER);
    if provider == op::PROVIDER {
        return create_op(
            &state,
            request.symbol.as_deref().unwrap_or_default(),
            isin.as_ref(),
            session.user.id,
        )
        .await;
    }
    if provider == MANUAL_PROVIDER {
        return create_manual(&state, &request, isin.as_ref(), session.user.id).await;
    }
    if provider != yahoo::PROVIDER {
        return Err(ApiError::bad_request(
            "unknown_provider",
            "the provider is `yahoo`, `op`, or `manual`",
        ));
    }
    let symbol = validate_symbol(request.symbol.as_deref().unwrap_or_default())?;
    if let Some(id) = instruments::id_by_listing(&state.pool, yahoo::PROVIDER, symbol).await? {
        return found(&state, StatusCode::OK, id).await;
    }
    if let Some(isin) = &isin {
        confirm_isin(&state, isin, symbol).await?;
    }
    let listing = state
        .market
        .yahoo
        .details(symbol)
        .await
        .map_err(|error| match error {
            MarketError::NotFound => {
                ApiError::bad_request("unknown_symbol", "Yahoo Finance does not know this symbol")
            }
            MarketError::Unsupported(kind) => ApiError::bad_request(
                "unsupported_kind",
                format!("Yahoo Finance lists this as {kind}, which Saffron does not hold"),
            ),
            error => provider_failure(&error),
        })?;
    let (stored, id) = store(&state, yahoo::PROVIDER, &listing, isin.as_ref(), None).await?;
    stored_reply(&state, session.user.id, stored, id, &listing.symbol).await
}

/// Adds the OP fund whose ISIN is `symbol`. The ISIN is checked against OP's
/// list, so an instrument never carries another fund's ISIN.
async fn create_op(
    state: &AppState,
    symbol: &str,
    isin: Option<&Isin>,
    user_id: i64,
) -> ApiResult<(StatusCode, Json<InstrumentView>)> {
    let code = Isin::parse(symbol)
        .ok_or_else(|| ApiError::bad_request("unknown_symbol", "OP's fund list carries ISINs"))?;
    if let Some(id) = instruments::id_by_listing(&state.pool, op::PROVIDER, code.as_str()).await? {
        return found(state, StatusCode::OK, id).await;
    }
    if !crate::settings::op_funds(state).await? {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "op_disabled",
            "OP fund data is turned off",
        ));
    }
    let Some(funds) = state.op_list.funds(state).await else {
        return Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "op_unavailable",
            "OP's fund list cannot be read now; try again later",
        ));
    };
    let fund = funds
        .iter()
        .find(|fund| fund.isin == code.as_str())
        .ok_or_else(|| {
            ApiError::bad_request("unknown_symbol", "OP's fund list does not carry this ISIN")
        })?;
    if isin.is_some_and(|isin| isin.as_str() != fund.isin) {
        return Err(ApiError::bad_request(
            "isin_mismatch",
            "the ISIN does not belong to this OP fund",
        ));
    }
    let listing = Listing {
        symbol: fund.isin.clone(),
        name: fund.name.clone(),
        kind: InstrumentKind::Fund,
        currency: op::CURRENCY.to_owned(),
        quote_currency: op::CURRENCY.to_owned(),
        exchange: None,
        timezone: None,
    };
    // A fund's region is where it invests, which OP names; its registration
    // country says nothing about that. An owner's own classification wins.
    let region = op_region(fund.region.as_deref());
    let (stored, id) = store(state, op::PROVIDER, &listing, Some(&code), Some(region)).await?;
    stored_reply(state, user_id, stored, id, &listing.symbol).await
}

/// Adds an instrument by hand, with no provider listing. Its name, currency,
/// and kind are the user's, and its ISIN is optional.
async fn create_manual(
    state: &AppState,
    request: &CreateRequest,
    isin: Option<&Isin>,
    user_id: i64,
) -> ApiResult<(StatusCode, Json<InstrumentView>)> {
    let name = validate_name(request.name.as_deref())?;
    let currency =
        crate::portfolios::validate_currency(request.currency.as_deref().unwrap_or_default())?;
    let kind = match request.kind.as_deref() {
        None => InstrumentKind::Fund,
        Some(raw) => InstrumentKind::parse(&raw.trim().to_ascii_lowercase()).ok_or_else(|| {
            ApiError::bad_request(
                "invalid_kind",
                "a kind is stock, etf, fund, bond, crypto, or other",
            )
        })?,
    };
    let new = NewInstrument {
        kind,
        name,
        isin: isin.map(Isin::as_str),
        currency: &currency,
    };
    let id = instruments::create_unlisted(&state.pool, new, state.clock.now())
        .await
        .map_err(|error| {
            if is_unique_violation(&error) {
                ApiError::conflict("isin_taken", "an instrument with this ISIN already exists")
            } else {
                error.into()
            }
        })?;
    let reply = found(state, StatusCode::CREATED, id).await?;
    let detail = serde_json::json!({ "name": name }).to_string();
    let entry = audit::Entry {
        user_id: Some(user_id),
        action: "instrument.create",
        target: Some(&reply.1.name),
        detail: Some(&detail),
    };
    record_audit(state, entry).await;
    Ok(reply)
}

/// The Saffron region an OP fund-region code names. A global fund is mixed, so
/// it stays `other` rather than borrowing its registration country.
fn op_region(code: Option<&str>) -> &'static str {
    match code
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase()
        .as_str()
    {
        "EUROPE" | "NORDIC" => "europe",
        "NORTH-AMERICA" => "north_america",
        "ASIA-DEVELOPING" => "emerging",
        _ => "other",
    }
}

/// The reply for a stored listing: its status, and an audit row when the store
/// changed anything.
async fn stored_reply(
    state: &AppState,
    user_id: i64,
    stored: Stored,
    id: i64,
    symbol: &str,
) -> ApiResult<(StatusCode, Json<InstrumentView>)> {
    let action = match stored {
        Stored::Created => Some("instrument.create"),
        Stored::Joined => Some("instrument.add_listing"),
        Stored::Known => None,
    };
    let status = if stored == Stored::Created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    let reply = found(state, status, id).await?;
    if let Some(action) = action {
        let detail = serde_json::json!({ "symbol": symbol }).to_string();
        let entry = audit::Entry {
            user_id: Some(user_id),
            action,
            target: Some(&reply.1.name),
            detail: Some(&detail),
        };
        record_audit(state, entry).await;
    }
    Ok(reply)
}

/// What [`store`] did with a listing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stored {
    /// Made a new instrument for it.
    Created,
    /// Added it to the instrument with the same ISIN.
    Joined,
    /// Found it already stored by a parallel request.
    Known,
}

/// `GET /api/instruments/{id}`
pub async fn show(
    State(state): State<AppState>,
    _: CurrentUser,
    PathParam(id): PathParam<i64>,
) -> ApiResult<Json<InstrumentView>> {
    let instrument = instruments::get(&state.pool, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(Json(view(&state, instrument).await?))
}

/// Body of `PUT /api/instruments/{id}/classification`.
#[derive(Debug, Deserialize)]
pub struct ClassificationRequest {
    asset_class: String,
    region: String,
}

/// `PUT /api/instruments/{id}/classification`: sets the asset class and region used
/// by the allocation. Instruments are shared, so any signed-in user may classify
/// one, as with a manual price; every call is audited, which keeps a change
/// traceable to its author.
pub async fn classify(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    PathParam(id): PathParam<i64>,
    JsonBody(request): JsonBody<ClassificationRequest>,
) -> ApiResult<Json<InstrumentView>> {
    let asset_class = validate_choice(&request.asset_class, &ASSET_CLASSES, "asset class")?;
    let region = validate_choice(&request.region, &REGIONS, "region")?;
    if !instruments::set_classification(&state.pool, id, &asset_class, &region).await? {
        return Err(ApiError::not_found());
    }
    let instrument = instruments::get(&state.pool, id)
        .await?
        .ok_or_else(|| ApiError::internal("a stored instrument cannot be read back"))?;
    let view = view(&state, instrument).await?;
    let detail = serde_json::json!({ "asset_class": asset_class, "region": region }).to_string();
    let entry = audit::Entry {
        user_id: Some(session.user.id),
        action: "instrument.classify",
        target: Some(&view.name),
        detail: Some(&detail),
    };
    record_audit(&state, entry).await;
    Ok(Json(view))
}

/// Body of `PUT /api/instruments/{id}/stand-in`.
#[derive(Debug, Deserialize)]
pub struct StandInRequest {
    /// Required: a Yahoo symbol chooses it, `null` returns to the default.
    /// An absent field or another type is refused, so no partial body clears
    /// the choice by accident.
    symbol: serde_json::Value,
}

/// `PUT /api/instruments/{id}/stand-in`: picks the index that fills this
/// instrument's odds when its own history is short, or returns it to the
/// default for its asset class and region.
///
/// Instruments are shared, so any signed-in user may set one, as with
/// classification; every call is audited.
pub async fn set_stand_in(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    PathParam(id): PathParam<i64>,
    JsonBody(request): JsonBody<StandInRequest>,
) -> ApiResult<Json<InstrumentView>> {
    let symbol = match request.symbol {
        serde_json::Value::Null => None,
        serde_json::Value::String(raw) => Some(validate_symbol(&raw)?.to_owned()),
        _ => {
            return Err(ApiError::bad_request(
                "invalid_symbol",
                "a stand-in symbol is a string or null",
            ));
        }
    };
    if !instruments::set_stand_in(&state.pool, id, symbol.as_deref()).await? {
        return Err(ApiError::not_found());
    }
    let instrument = instruments::get(&state.pool, id)
        .await?
        .ok_or_else(|| ApiError::internal("a stored instrument cannot be read back"))?;
    let view = view(&state, instrument).await?;
    let detail = serde_json::json!({ "symbol": symbol }).to_string();
    let entry = audit::Entry {
        user_id: Some(session.user.id),
        action: "instrument.stand_in",
        target: Some(&view.name),
        detail: Some(&detail),
    };
    record_audit(&state, entry).await;
    Ok(Json(view))
}

/// Stores `listing`: on the instrument with `isin` when Saffron has one, or as a
/// new instrument, and sets `region` when the instrument has none, all in one
/// transaction. A parallel request may store it first; that is not an error.
async fn store(
    state: &AppState,
    provider: &str,
    listing: &Listing,
    isin: Option<&Isin>,
    region: Option<&str>,
) -> ApiResult<(Stored, i64)> {
    let new_listing = NewListing {
        provider,
        symbol: &listing.symbol,
        exchange: listing.exchange.as_deref(),
        currency: &listing.quote_currency,
        timezone: listing.timezone.as_deref(),
    };
    let existing = match isin {
        Some(isin) => instruments::id_by_isin(&state.pool, isin.as_str()).await?,
        None => None,
    };
    let stored = if let Some(id) = existing {
        instruments::add_listing_with_region(&state.pool, id, new_listing, region)
            .await
            .map(|()| (Stored::Joined, id))
    } else {
        let new = NewInstrument {
            kind: listing.kind,
            name: &listing.name,
            isin: isin.map(Isin::as_str),
            currency: &listing.currency,
        };
        instruments::create_with_region(&state.pool, new, new_listing, region, state.clock.now())
            .await
            .map(|id| (Stored::Created, id))
    };
    match stored {
        Ok(stored) => Ok(stored),
        Err(error) if is_unique_violation(&error) => {
            // A parallel request committed the instrument first. If that was a
            // create at another provider, this listing and its region are not
            // stored yet; a retry adds both. The race cannot be reproduced in a
            // test, so the branch answers the stored instrument as it is.
            let id = instruments::id_by_listing(&state.pool, provider, &listing.symbol).await?;
            let id = match (id, isin) {
                (Some(id), _) => Some(id),
                (None, Some(isin)) => instruments::id_by_isin(&state.pool, isin.as_str()).await?,
                (None, None) => None,
            };
            id.map(|id| (Stored::Known, id))
                .ok_or_else(|| ApiError::internal(error))
        }
        Err(error) => Err(error.into()),
    }
}

/// Refuses an ISIN under which Yahoo does not list `symbol`, so an instrument
/// never carries another instrument's ISIN.
async fn confirm_isin(state: &AppState, isin: &Isin, symbol: &str) -> ApiResult<()> {
    let hits = match state.market.yahoo.search(isin.as_str()).await {
        Ok(hits) => hits,
        Err(MarketError::NotFound) => Vec::new(),
        Err(error) => return Err(provider_failure(&error)),
    };
    if hits
        .iter()
        .any(|hit| hit.symbol.eq_ignore_ascii_case(symbol))
    {
        return Ok(());
    }
    Err(ApiError::bad_request(
        "isin_mismatch",
        "Yahoo Finance does not list this symbol under that ISIN",
    ))
}

async fn found(
    state: &AppState,
    status: StatusCode,
    id: i64,
) -> ApiResult<(StatusCode, Json<InstrumentView>)> {
    let instrument = instruments::get(&state.pool, id)
        .await?
        .ok_or_else(|| ApiError::internal("a stored instrument cannot be read back"))?;
    Ok((status, Json(view(state, instrument).await?)))
}

fn provider_failure(error: &MarketError) -> ApiError {
    tracing::warn!(%error, provider = yahoo::PROVIDER, "market data request failed");
    match error {
        MarketError::BadResponse(_) => ApiError::new(
            StatusCode::BAD_GATEWAY,
            "provider_error",
            "Yahoo Finance answered in an unexpected form",
        ),
        _ => ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "provider_unavailable",
            "Yahoo Finance cannot be reached now; try again later",
        ),
    }
}

fn validate_query(raw: &str) -> ApiResult<&str> {
    let text = raw.trim();
    if text.is_empty()
        || text.chars().count() > MAX_QUERY_CHARS
        || text.chars().any(char::is_control)
    {
        return Err(ApiError::bad_request(
            "invalid_query",
            format!("a lookup has 1 to {MAX_QUERY_CHARS} characters"),
        ));
    }
    Ok(text)
}

fn validate_symbol(raw: &str) -> ApiResult<&str> {
    // Yahoo symbols use letters, digits, and `.-^=_`. Requiring a letter or digit
    // also keeps `.` and `..` from changing the request path.
    let symbol = raw.trim();
    let allowed = |c: char| c.is_ascii_alphanumeric() || ".-^=_".contains(c);
    if symbol.chars().count() > MAX_SYMBOL_CHARS
        || !symbol.chars().all(allowed)
        || !symbol.chars().any(|c| c.is_ascii_alphanumeric())
    {
        return Err(ApiError::bad_request(
            "invalid_symbol",
            format!(
                "a symbol has 1 to {MAX_SYMBOL_CHARS} letters, digits, or the characters . - ^ = _"
            ),
        ));
    }
    Ok(symbol)
}

pub(crate) fn validate_isin(raw: &str) -> ApiResult<Isin> {
    Isin::parse(raw).ok_or_else(|| {
        ApiError::bad_request(
            "invalid_isin",
            "an ISIN has 12 characters and a valid check digit",
        )
    })
}

fn validate_name(raw: Option<&str>) -> ApiResult<&str> {
    let name = raw.unwrap_or_default().trim();
    if name.is_empty()
        || name.chars().count() > MAX_NAME_CHARS
        || name.chars().any(char::is_control)
    {
        return Err(ApiError::bad_request(
            "invalid_name",
            format!("an instrument name has 1 to {MAX_NAME_CHARS} characters"),
        ));
    }
    Ok(name)
}

/// A classification value: trimmed, lower case, and one of `allowed`.
fn validate_choice(raw: &str, allowed: &[&str], name: &str) -> ApiResult<String> {
    let value = raw.trim().to_ascii_lowercase();
    if !allowed.contains(&value.as_str()) {
        return Err(ApiError::bad_request(
            "invalid_classification",
            format!("`{value}` is not a known {name}"),
        ));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_op_region_code_names_the_investment_region() {
        assert_eq!(op_region(Some("EUROPE")), "europe");
        assert_eq!(op_region(Some(" nordic ")), "europe");
        assert_eq!(op_region(Some("NORTH-AMERICA")), "north_america");
        assert_eq!(op_region(Some("ASIA-DEVELOPING")), "emerging");
        assert_eq!(op_region(Some("SOMETHING-NEW")), "other");
        assert_eq!(op_region(Some("GLOBAL")), "other");
        assert_eq!(op_region(None), "other");
    }
}
