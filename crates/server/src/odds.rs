//! Data odds for one instrument inside a portfolio: rolling-period shares over
//! its stored closes, with the stand-in index filling a horizon its own history
//! cannot reach.

use std::sync::Arc;

use axum::{Json, extract::State};
use jiff::{Span, civil::Date};
use rust_decimal::Decimal;
use saffron_core::{
    odds::{self, Odds},
    performance::Close,
};
use saffron_db::{
    decimal,
    fx::{self, Day},
    instruments,
    portfolios::Portfolio,
    prices::{self, Price},
};
use saffron_market::{History, MarketError};
use serde::{Deserialize, Serialize};

use crate::{
    error::{ApiError, ApiResult},
    instruments::StandInView,
    performance::priced_benchmark,
    portfolios::guard::PortfolioAccess,
    request::PathParam,
    state::AppState,
};

/// A share over a set of measured periods, as decimal text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareView {
    /// The share, in percent.
    pub percent: String,
    /// How many periods it was measured over.
    pub periods: usize,
}

/// Where a horizon's figures came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OddsSource {
    /// The instrument's own stored closes.
    Instrument,
    /// The labelled stand-in index's history.
    StandIn,
    /// No complete period, from either.
    None,
}

impl OddsSource {
    /// The name the stored snapshot uses; the view serializes the variant.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Instrument => "instrument",
            Self::StandIn => "stand_in",
            Self::None => "none",
        }
    }
}

/// One horizon's data odds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HorizonView {
    /// The horizon, in years.
    pub years: i64,
    /// How many complete periods were measured.
    pub periods: usize,
    /// The share ending above its start, in percent.
    pub positive_percent: String,
    /// The share beating the benchmark, when one is priced.
    pub beat: Option<ShareView>,
    /// The share falling twenty percent or more inside, in percent.
    pub fell_percent: String,
    /// The best, median, and worst period return, in percent.
    pub best_percent: Option<String>,
    /// The median period return, in percent.
    pub median_percent: Option<String>,
    /// The worst period return, in percent.
    pub worst_percent: Option<String>,
    /// Where the figures came from.
    pub source: OddsSource,
    /// The stand-in the figures rest on, when `source` is `StandIn`.
    pub stand_in: Option<StandInView>,
}

/// One instrument's data odds inside a portfolio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OddsView {
    /// The benchmark measured against, when one is priced.
    pub benchmark: Option<String>,
    /// One entry per horizon, in the outlook's order.
    pub horizons: Vec<HorizonView>,
}

/// The path parameters of the odds route; the portfolio comes from the nest.
#[derive(Debug, Deserialize)]
pub struct OddsParams {
    instrument_id: i64,
}

/// `GET /api/portfolios/{portfolio_id}/instruments/{instrument_id}/odds`.
pub async fn show(
    State(state): State<AppState>,
    access: PortfolioAccess,
    PathParam(params): PathParam<OddsParams>,
) -> ApiResult<Json<OddsView>> {
    let instrument = instruments::get(&state.pool, params.instrument_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let today = today(&state);
    Ok(Json(
        figures(&state, &access.0.portfolio, &instrument, today)
            .await?
            .view,
    ))
}

/// The odds plus the facts a caller needs beside them: the priced benchmark
/// they were measured against, and the stand-in a horizon rested on.
pub(crate) struct Figures {
    /// What the odds endpoint serves.
    pub view: OddsView,
    /// The benchmark's id and latest close, when one is priced.
    pub benchmark: Option<(i64, Price)>,
    /// The symbol of the stand-in a horizon used, when one did.
    pub stand_in: Option<String>,
    /// The chosen figures per horizon with where each came from, as the prompt
    /// builder needs them.
    pub facts: Vec<(Odds, OddsSource)>,
}

/// The odds for `instrument` in `portfolio` on `today`.
pub(crate) async fn figures(
    state: &AppState,
    portfolio: &Portfolio,
    instrument: &instruments::Instrument,
    today: Date,
) -> ApiResult<Figures> {
    let Ok(from) = today.checked_sub(Span::new().years(crate::refresh::HISTORY_YEARS)) else {
        return Err(ApiError::internal("the odds window is out of range"));
    };
    let converted = Converted::between(state, from, today, &portfolio.base_currency).await?;

    let points = prices::history(&state.pool, instrument.id, from).await?;
    let own = converted.series(&points);
    let (benchmark, benchmark_closes) =
        benchmark_series(state, portfolio, &converted, from).await?;
    let own_odds = odds::horizons(&own, benchmark_closes.as_deref());

    let stand_in = crate::instruments::stand_in_of(instrument);
    let mut stand_in_odds = None;
    if own_odds.iter().any(|horizon| !horizon.has_history())
        && let Some(stand_in) = &stand_in
    {
        match stand_in_history(state, &stand_in.symbol, from, today).await {
            Ok(history) => {
                let closes = converted.fetched(&history);
                stand_in_odds = Some(odds::horizons(&closes, benchmark_closes.as_deref()));
            }
            Err(error) => {
                tracing::warn!(%error, symbol = %stand_in.symbol, "stand-in history failed");
            }
        }
    }

    let mut used = None;
    let mut horizons = Vec::with_capacity(own_odds.len());
    let mut chosen = Vec::with_capacity(own_odds.len());
    for (index, own) in own_odds.iter().enumerate() {
        let stand_in_figures = stand_in_odds.as_ref().map(|all| &all[index]);
        let (figures, source) = match stand_in_figures {
            Some(figures) if !own.has_history() && figures.has_history() => {
                (figures, OddsSource::StandIn)
            }
            _ if own.has_history() => (own, OddsSource::Instrument),
            _ => (own, OddsSource::None),
        };
        if source == OddsSource::StandIn {
            used = stand_in.as_ref().map(|stand_in| stand_in.symbol.clone());
        }
        chosen.push((figures.clone(), source));
        horizons.push(horizon_view(figures, source, stand_in.as_ref()));
    }
    Ok(Figures {
        view: OddsView {
            benchmark: benchmark.as_ref().map(|(_, name, _)| name.clone()),
            horizons,
        },
        benchmark: benchmark.map(|(id, _, price)| (id, price)),
        stand_in: used,
        facts: chosen,
    })
}

/// The day's civil date in the installation's zone.
pub(crate) fn today(state: &AppState) -> Date {
    state
        .clock
        .now()
        .to_zoned_datetime(state.timezone.clone())
        .date()
}

/// The stand-in's history for the local day, fetched once and reused by later
/// views, so a page reload does not ask the provider again.
async fn stand_in_history(
    state: &AppState,
    symbol: &str,
    from: Date,
    today: Date,
) -> Result<Arc<History>, MarketError> {
    if let Some(history) = cached_history(state, symbol, today) {
        return Ok(history);
    }
    let history = Arc::new(state.market.yahoo.history(symbol, from, today).await?);
    let mut cache = state
        .stand_in_history
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    cache.retain(|_, (fetched, _)| *fetched == today);
    cache.insert(symbol.to_owned(), (today, Arc::clone(&history)));
    Ok(history)
}

/// The day's cached stand-in history, when one was fetched today.
fn cached_history(state: &AppState, symbol: &str, today: Date) -> Option<Arc<History>> {
    let cache = state
        .stand_in_history
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    cache
        .get(symbol)
        .filter(|(fetched, _)| *fetched == today)
        .map(|(_, history)| Arc::clone(history))
}

/// The portfolio's benchmark id, name, latest close, and converted closes,
/// when one is priced.
async fn benchmark_series(
    state: &AppState,
    portfolio: &Portfolio,
    converted: &Converted,
    from: Date,
) -> ApiResult<(Option<(i64, String, Price)>, Option<Vec<Close>>)> {
    let Some((id, price)) = priced_benchmark(state, portfolio).await? else {
        return Ok((None, None));
    };
    let name = instruments::get(&state.pool, id)
        .await?
        .map_or_else(|| id.to_string(), |instrument| instrument.name);
    let points = prices::history(&state.pool, id, from).await?;
    Ok((Some((id, name, price)), Some(converted.series(&points))))
}

/// One horizon's figures, with the source that produced them.
fn horizon_view(figures: &Odds, source: OddsSource, stand_in: Option<&StandInView>) -> HorizonView {
    HorizonView {
        years: figures.years,
        periods: figures.periods,
        positive_percent: decimal::to_text(figures.positive_percent),
        beat: figures.beat.map(|share| ShareView {
            percent: decimal::to_text(share.percent),
            periods: share.periods,
        }),
        fell_percent: decimal::to_text(figures.fell_percent),
        best_percent: figures.best_percent.map(decimal::to_text),
        median_percent: figures.median_percent.map(decimal::to_text),
        worst_percent: figures.worst_percent.map(decimal::to_text),
        source,
        stand_in: (source == OddsSource::StandIn)
            .then(|| stand_in.cloned())
            .flatten(),
    }
}

/// Stored prices converted to the portfolio's base currency. A point whose
/// rate is missing is dropped, as the calls' scoring does, so a wrong return is
/// never computed.
struct Converted {
    base: String,
    days: Vec<(Date, Day)>,
}

impl Converted {
    async fn between(state: &AppState, from: Date, to: Date, base: &str) -> ApiResult<Self> {
        Ok(Self {
            base: base.to_owned(),
            days: fx::between_with_prior(&state.pool, from, to).await?,
        })
    }

    fn series(&self, points: &[Price]) -> Vec<Close> {
        points
            .iter()
            .filter_map(|point| {
                Some(Close {
                    date: point.date,
                    value: self.value(point.date, point.close, &point.currency)?,
                })
            })
            .collect()
    }

    fn fetched(&self, history: &History) -> Vec<Close> {
        history
            .closes
            .iter()
            .filter_map(|close| {
                Some(Close {
                    date: close.date,
                    value: self.value(close.date, close.close, &history.currency)?,
                })
            })
            .collect()
    }

    fn value(&self, date: Date, amount: Decimal, currency: &str) -> Option<Decimal> {
        if currency == self.base {
            return Some(amount);
        }
        let day = fx::day_at(&self.days, date)?;
        fx::convert_with(day, amount, currency, &self.base)
    }
}
