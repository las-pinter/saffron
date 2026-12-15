//! Stress tests: what three past crises would have done to today's book, and
//! what a hypothetical shock to one region, sector, or currency would cost.
//!
//! A replay asks each holding's own stored closes for the window's return,
//! converted to the base currency on each day, so the window's FX move counts.
//! A holding whose history does not reach the window replays on its stand-in
//! index, labelled; one with neither is named and counts as no change.

use std::collections::{BTreeMap, HashMap};

use axum::{Json, extract::State};
use jiff::{Span, civil::Date};
use rust_decimal::Decimal;
use saffron_core::performance::Close;
use saffron_db::{decimal, instruments, portfolios::Portfolio, prices, transactions};
use serde::{Deserialize, Serialize};

use crate::{
    error::{ApiError, ApiResult},
    exposure,
    fx_window::FxWindow,
    performance,
    portfolios::guard::PortfolioAccess,
    request::JsonBody,
    state::AppState,
};

/// A percent and a money amount keep four and two decimals.
const PLACES: u32 = 4;
/// Money keeps cents.
const MONEY: u32 = 2;
/// How far before a window its entering close may sit: a year, so a holiday
/// week or a suspended listing still finds the price the window started from.
const LOOKBACK_DAYS: i64 = 400;
/// The furthest back any window asks.
fn earliest() -> Date {
    day(2008, 1, 1)
        .checked_sub(Span::new().days(LOOKBACK_DAYS))
        .unwrap_or_else(|_| day(2008, 1, 1))
}
/// The furthest forward any window asks.
fn latest() -> Date {
    day(2022, 12, 31)
}

/// A civil day.
fn day(year: i16, month: i8, day: i8) -> Date {
    Date::new(year, month, day).expect("a fixed calendar day")
}

/// One past crisis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    /// The key the API and the page name it by.
    pub key: &'static str,
    /// Its first day.
    pub from: Date,
    /// Its last day.
    pub to: Date,
}

/// The crises the replay walks, in display order.
#[must_use]
pub fn windows() -> [Window; 3] {
    [
        Window {
            key: "gfc_2008",
            from: day(2008, 1, 1),
            to: day(2008, 12, 31),
        },
        Window {
            key: "covid_2020",
            from: day(2020, 2, 19),
            to: day(2020, 3, 23),
        },
        Window {
            key: "rates_2022",
            from: day(2022, 1, 1),
            to: day(2022, 12, 31),
        },
    ]
}

/// A holding that replayed on a stand-in index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandInUse {
    /// The holding's name.
    pub name: String,
    /// The index's symbol.
    pub symbol: String,
}

/// One crisis replayed against today's book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayView {
    /// The crisis's key.
    pub key: String,
    /// Its first day.
    pub from: String,
    /// Its last day.
    pub to: String,
    /// The portfolio's value today, in the base currency.
    pub value: String,
    /// What the book would have done: negative for a loss.
    pub change: String,
    /// The same change as a percent of the value.
    pub percent: String,
    /// The holdings that replayed on a stand-in.
    pub stand_ins: Vec<StandInUse>,
    /// The holdings neither history nor a stand-in could measure.
    pub unmeasured: Vec<String>,
}

/// The answer to `GET /api/portfolios/{id}/stress`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StressView {
    /// The ISO 4217 currency the losses are in.
    pub base_currency: String,
    /// The day the book was read.
    pub as_of: String,
    /// One entry per crisis, in display order.
    pub replays: Vec<ReplayView>,
}

/// Body of `POST /api/portfolios/{id}/stress/shock`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShockRequest {
    /// `region`, `sector`, or `currency`.
    pub kind: String,
    /// The bucket's key, such as `north_america` or `USD`.
    pub key: String,
    /// The hypothetical change, in percent: `-15` is a fall of fifteen.
    pub shock: String,
}

/// What one shock would cost.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShockView {
    /// The bucket's dimension.
    pub kind: String,
    /// The bucket's key.
    pub key: String,
    /// The change applied, in percent.
    pub shock: String,
    /// The portfolio's value today, in the base currency.
    pub value: String,
    /// The bucket's share of that value, in the base currency.
    pub exposed: String,
    /// That share as a percent of the value.
    pub exposed_percent: String,
    /// What the book would do: negative for a loss.
    pub change: String,
    /// The same change as a percent of the value.
    pub percent: String,
    /// Whether the exposure map holds that bucket at all, so a misspelled key
    /// is never read as an empty one.
    pub known: bool,
}

/// `GET /api/portfolios/{portfolio_id}/stress`
pub async fn show(
    State(state): State<AppState>,
    access: PortfolioAccess,
) -> ApiResult<Json<StressView>> {
    Ok(Json(view(&state, &access.0.portfolio).await?))
}

/// `POST /api/portfolios/{portfolio_id}/stress/shock`: one hypothetical change
/// to one bucket of the exposure map.
pub async fn shock(
    State(state): State<AppState>,
    access: PortfolioAccess,
    JsonBody(request): JsonBody<ShockRequest>,
) -> ApiResult<Json<ShockView>> {
    let kind = Kind::parse(&request.kind)?;
    let shock = shock_percent(&request.shock)?;
    let map = exposure::view(&state, &access.0.portfolio).await?;
    let value = map.total.parse::<Decimal>().map_err(ApiError::internal)?;
    let bucket = kind
        .buckets(&map)
        .iter()
        .find(|bucket| bucket.key == request.key);
    let share = bucket
        .and_then(|bucket| bucket.percent.parse::<Decimal>().ok())
        .unwrap_or(Decimal::ZERO);
    let exposed = (value * share / Decimal::ONE_HUNDRED).round_dp(MONEY);
    let change = (exposed * shock / Decimal::ONE_HUNDRED).round_dp(MONEY);
    Ok(Json(ShockView {
        kind: kind.as_str().to_owned(),
        key: request.key,
        shock: decimal::to_text(shock),
        value: decimal::to_text(value),
        exposed: decimal::to_text(exposed),
        exposed_percent: decimal::to_text(share),
        change: decimal::to_text(change),
        percent: decimal::to_text(percent_change(change, value)),
        known: bucket.is_some(),
    }))
}

/// The bucket dimensions a shock may name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Region,
    Sector,
    Currency,
}

impl Kind {
    /// The dimension a request names.
    fn parse(text: &str) -> ApiResult<Self> {
        Ok(match text {
            "region" => Self::Region,
            "sector" => Self::Sector,
            "currency" => Self::Currency,
            _ => {
                return Err(ApiError::bad_request(
                    "invalid_shock",
                    "a shock is by region, sector, or currency",
                ));
            }
        })
    }

    /// The word the API answers with.
    fn as_str(self) -> &'static str {
        match self {
            Self::Region => "region",
            Self::Sector => "sector",
            Self::Currency => "currency",
        }
    }

    /// The exposure map's buckets of this dimension.
    fn buckets(self, map: &exposure::ExposureView) -> &[exposure::BucketView] {
        match self {
            Self::Region => &map.regions,
            Self::Sector => &map.sectors,
            Self::Currency => &map.currencies,
        }
    }
}

/// A shock from its decimal text, between a total loss and a doubling.
fn shock_percent(text: &str) -> ApiResult<Decimal> {
    let value = decimal::from_text(text.trim()).map_err(|error| {
        ApiError::bad_request(
            "invalid_shock",
            format!("the shock is not a decimal: {error}"),
        )
    })?;
    let hundred = Decimal::ONE_HUNDRED;
    if value < -hundred || value > hundred {
        return Err(ApiError::bad_request(
            "invalid_shock",
            "the shock is between -100 and 100 percent",
        ));
    }
    Ok(value)
}

/// The stress replays of `portfolio`.
pub(crate) async fn view(state: &AppState, portfolio: &Portfolio) -> ApiResult<StressView> {
    let today = crate::odds::today(state);
    let before = today.checked_sub(Span::new().days(1)).unwrap_or(today);
    let stored = transactions::list(&state.pool, portfolio.id).await?;
    let (report, _) = performance::report_of(state, portfolio, stored, before, today).await?;
    // One value per instrument: several accounts can hold the same one.
    let mut values: BTreeMap<i64, Decimal> = BTreeMap::new();
    for row in &report.holdings {
        *values.entry(row.instrument_id).or_default() += row.value;
    }
    // The share of the book the replay can explain. An overdrawn book's net
    // worth sits below its holdings, and a negative one would flip the sign of
    // every percent, so the value is never below what the holdings are worth.
    let holdings: Decimal = values.values().copied().sum();
    let value = report
        .points
        .last()
        .map_or(holdings, |point| point.value)
        .max(holdings);

    // One read of the whole span covers every window.
    let ids: Vec<i64> = values.keys().copied().collect();
    let fx = FxWindow::between(state, earliest(), latest(), &portfolio.base_currency).await?;
    let mut series: BTreeMap<i64, Vec<prices::Price>> = BTreeMap::new();
    for price in prices::between(&state.pool, &ids, earliest(), latest()).await? {
        series.entry(price.instrument_id).or_default().push(price);
    }
    let closes: HashMap<i64, Vec<Close>> = series
        .into_iter()
        .map(|(id, points)| (id, fx.closes(&points)))
        .collect();

    let mut names: HashMap<i64, String> = HashMap::with_capacity(ids.len());
    let mut instruments: HashMap<i64, instruments::Instrument> = HashMap::with_capacity(ids.len());
    for id in &ids {
        let instrument = instruments::get(&state.pool, *id)
            .await?
            .ok_or_else(|| ApiError::internal("a holding names an unknown instrument"))?;
        names.insert(*id, instrument.name.clone());
        instruments.insert(*id, instrument);
    }

    let mut stand_ins: HashMap<String, Vec<Close>> = HashMap::new();
    let mut replays = Vec::with_capacity(3);
    for window in windows() {
        let mut change = Decimal::ZERO;
        let mut used = Vec::new();
        let mut unmeasured = Vec::new();
        for (id, holding_value) in &values {
            let own = closes.get(id).map_or(&[][..], Vec::as_slice);
            let mut share = window_return(own, window);
            if share.is_none()
                && let Some(stand_in) = instruments
                    .get(id)
                    .and_then(crate::instruments::stand_in_of)
            {
                let symbol = &stand_in.symbol;
                if !stand_ins.contains_key(symbol) {
                    let fetched = stand_in_history(state, symbol, today, &fx).await;
                    stand_ins.insert(symbol.clone(), fetched);
                }
                share = window_return(stand_ins.get(symbol).map_or(&[][..], Vec::as_slice), window);
                if share.is_some() {
                    used.push(StandInUse {
                        name: names.get(id).cloned().unwrap_or_default(),
                        symbol: symbol.clone(),
                    });
                }
            }
            match share {
                Some(share) => change += *holding_value * share,
                None => unmeasured.push(names.get(id).cloned().unwrap_or_default()),
            }
        }
        let change = change.round_dp(MONEY);
        replays.push(ReplayView {
            key: window.key.to_owned(),
            from: window.from.to_string(),
            to: window.to.to_string(),
            value: decimal::to_text(value.round_dp(MONEY)),
            change: decimal::to_text(change),
            percent: decimal::to_text(percent_change(change, value)),
            stand_ins: used,
            unmeasured,
        });
    }
    Ok(StressView {
        base_currency: portfolio.base_currency.clone(),
        as_of: today.to_string(),
        replays,
    })
}

/// The stand-in's closes in the base currency, cut to the span the windows
/// read; empty when the provider cannot answer, so the holding reads unmeasured
/// rather than invented. The history itself is shared with the data odds, which
/// fetches it once per symbol and day.
async fn stand_in_history(
    state: &AppState,
    symbol: &str,
    today: Date,
    fx: &FxWindow,
) -> Vec<Close> {
    let Some(history) = crate::stand_in::history(state, symbol, earliest(), today).await else {
        return Vec::new();
    };
    fx.history_closes(&history)
        .into_iter()
        .filter(|close| close.date <= latest())
        .collect()
}

/// The window's return: from the last close on or before its start to the last
/// close on or before its end.
///
/// `None` when there is no such close, when the last one before the window is
/// older than the lookback (so it is not the price the window entered at), when
/// nothing traded between the two days, or when the start is not positive. A
/// `None` is a history too short or too still for the window, which is how the
/// stand-in and the unmeasured list come in.
fn window_return(closes: &[Close], window: Window) -> Option<Decimal> {
    let floor = window
        .from
        .checked_sub(Span::new().days(LOOKBACK_DAYS))
        .ok()?;
    let start = closes.iter().rfind(|c| c.date <= window.from)?;
    let end = closes.iter().rfind(|c| c.date <= window.to)?;
    if start.date < floor || end.date <= start.date || start.value <= Decimal::ZERO {
        return None;
    }
    Some(end.value / start.value - Decimal::ONE)
}

/// `change` as a percent of `value`, rounded; zero when there is nothing to
/// measure against.
fn percent_change(change: Decimal, value: Decimal) -> Decimal {
    if value.is_zero() {
        return Decimal::ZERO;
    }
    (change / value * Decimal::ONE_HUNDRED).round_dp(PLACES)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A close on `day`.
    fn close(day: &str, value: &str) -> Close {
        Close {
            date: day.parse().expect("a date"),
            value: value.parse().expect("a close"),
        }
    }

    #[test]
    fn an_old_close_is_not_the_price_a_window_entered_at() {
        let window = Window {
            key: "rates_2022",
            from: day(2022, 1, 1),
            to: day(2022, 12, 31),
        };

        // The last close before the window is fourteen years old, so the book
        // did not enter 2022 at it and there is no reading to give.
        let ancient = [close("2008-12-31", "100"), close("2022-12-30", "90")];
        assert_eq!(window_return(&ancient, window), None);

        // The close the window entered at is the one just before it.
        let entered = [close("2021-12-31", "100"), close("2022-12-30", "90")];
        assert_eq!(
            window_return(&entered, window),
            Some("-0.1".parse().expect("decimal"))
        );

        // Nothing traded between the two days: no reading either.
        let still = [close("2021-12-31", "100")];
        assert_eq!(window_return(&still, window), None);
    }
}
