//! The portfolio's risk figures: seven measures of how concentrated, lopsided,
//! and jumpy the book is, each coloured by an amber and red line the portfolio
//! may set for itself.

use std::collections::BTreeMap;

use axum::{Json, extract::State};
use jiff::{Span, civil::Date};
use rust_decimal::Decimal;
use rust_decimal::prelude::{FromPrimitive, ToPrimitive};
use saffron_core::{
    performance::{HoldingValue, Point},
    risk::{Figure, Thresholds, level_of},
};
use saffron_db::{decimal, portfolios::Portfolio, risk, targets, transactions};
use serde::{Deserialize, Serialize};

use crate::{
    auth::extract::CurrentUser,
    error::{ApiError, ApiResult},
    exposure::{self, GLOBAL, UNKNOWN},
    performance,
    portfolios::{self, guard::PortfolioAccess},
    request::{JsonBody, PathParam},
    state::AppState,
    users::record_audit,
};

/// The days a year of calendar-day returns is annualised over.
const DAYS_PER_YEAR: f64 = 365.0;
/// How far back the drawdown and the volatility series look, in years.
pub const WINDOW_YEARS: i64 = 5;
/// A percent keeps four decimals.
const PLACES: u32 = 4;
/// A return series shorter than this reads no volatility.
const MIN_RETURNS: usize = 2;

/// One risk figure as the API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FigureView {
    /// The figure's key.
    pub key: String,
    /// What it measured, in percent or percentage points; `null` when the
    /// portfolio has nothing to measure it on.
    pub value: Option<String>,
    /// `percent` or `percentage_points`.
    pub unit: String,
    /// `green`, `amber`, or `red`.
    pub level: String,
    /// The amber line in force.
    pub amber: String,
    /// The red line in force.
    pub red: String,
    /// Whether the line is the portfolio's own rather than the default.
    pub custom: bool,
}

/// The answer to `GET /api/portfolios/{id}/risk` and to a threshold change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiskView {
    /// The ISO 4217 currency the portfolio is valued in.
    pub base_currency: String,
    /// The day the figures are as of.
    pub as_of: String,
    /// Every figure, in display order.
    pub figures: Vec<FigureView>,
}

/// Body of `PUT /api/portfolios/{id}/risk/thresholds/{figure}`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThresholdRequest {
    /// The amber line, in the figure's unit.
    pub amber: String,
    /// The red line, above the amber one.
    pub red: String,
}

/// `GET /api/portfolios/{portfolio_id}/risk`
pub async fn show(
    State(state): State<AppState>,
    access: PortfolioAccess,
) -> ApiResult<Json<RiskView>> {
    Ok(Json(view(&state, &access.0.portfolio).await?))
}

/// `PUT /api/portfolios/{portfolio_id}/risk/thresholds/{figure}`: the
/// portfolio's own amber and red lines for one figure. The route guard holds it
/// to an editor on an active portfolio.
pub async fn set_threshold(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
    PathParam((_, figure)): PathParam<(i64, String)>,
    JsonBody(request): JsonBody<ThresholdRequest>,
) -> ApiResult<Json<RiskView>> {
    let figure = Figure::parse(&figure).ok_or_else(ApiError::not_found)?;
    let lines = Thresholds {
        amber: line(&request.amber, "amber")?,
        red: line(&request.red, "red")?,
    };
    if lines.amber >= lines.red {
        return Err(ApiError::bad_request(
            "thresholds_out_of_order",
            "the red line must sit above the amber one",
        ));
    }
    let portfolio = &access.0.portfolio;
    risk::store(&state.pool, portfolio.id, &[(figure, lines)]).await?;
    let detail = serde_json::json!({
        "figure": figure.as_str(),
        "amber": decimal::to_text(lines.amber),
        "red": decimal::to_text(lines.red),
    })
    .to_string();
    record_audit(
        &state,
        portfolios::entry(
            &session.user,
            &access.0,
            "portfolio.risk_threshold",
            Some(&detail),
        ),
    )
    .await;
    Ok(Json(view(&state, portfolio).await?))
}

/// A threshold from its decimal text, which is never negative.
fn line(text: &str, name: &str) -> ApiResult<Decimal> {
    let value = decimal::from_text(text.trim()).map_err(|error| {
        ApiError::bad_request(
            "invalid_threshold",
            format!("the {name} line is not a decimal: {error}"),
        )
    })?;
    if value.is_sign_negative() && !value.is_zero() {
        return Err(ApiError::bad_request(
            "invalid_threshold",
            format!("the {name} line is negative"),
        ));
    }
    Ok(value)
}

/// The risk figures of `portfolio`.
pub(crate) async fn view(state: &AppState, portfolio: &Portfolio) -> ApiResult<RiskView> {
    let today = state
        .clock
        .now()
        .to_zoned_datetime(state.timezone.clone())
        .date();
    let from = today
        .checked_sub(Span::new().years(WINDOW_YEARS))
        .unwrap_or(today);
    let stored = transactions::list(&state.pool, portfolio.id).await?;
    let (report, _) = performance::report_of(state, portfolio, stored, from, today).await?;
    let map = exposure::view(state, portfolio).await?;
    let targets = targets::get(&state.pool, portfolio.id).await?;

    let measurements = Measurements {
        largest_holding: largest_holding(&report.holdings),
        largest_region: largest_named_of(&map.regions),
        largest_sector: largest_of(&map.sectors),
        outside_base_currency: outside_share(&map, &portfolio.base_currency),
        equity_above_target: equity_above_target(&map, targets.asset_class.get("equity")),
        volatility: volatility(&report.points, today),
        drawdown: drawdown(&report.points, from),
    };

    let own = risk::thresholds(&state.pool, portfolio.id).await?;
    let figures = Figure::ALL
        .iter()
        .map(|figure| {
            let custom = own.get(figure).copied();
            let lines = custom.unwrap_or_else(|| figure.defaults());
            let (value, level) = coloured(measurements.of(*figure), lines);
            FigureView {
                key: figure.as_str().to_owned(),
                value: value.map(decimal::to_text),
                unit: unit_of(*figure).to_owned(),
                level,
                amber: decimal::to_text(lines.amber),
                red: decimal::to_text(lines.red),
                custom: custom.is_some(),
            }
        })
        .collect();
    Ok(RiskView {
        base_currency: portfolio.base_currency.clone(),
        as_of: today.to_string(),
        figures,
    })
}

/// What each figure measured, before its thresholds are applied.
#[derive(Debug, Default)]
struct Measurements {
    largest_holding: Option<Decimal>,
    largest_region: Option<Decimal>,
    largest_sector: Option<Decimal>,
    outside_base_currency: Option<Decimal>,
    equity_above_target: Option<Decimal>,
    volatility: Option<Decimal>,
    drawdown: Option<Decimal>,
}

impl Measurements {
    /// The value of `figure`.
    fn of(&self, figure: Figure) -> Option<Decimal> {
        match figure {
            Figure::LargestHolding => self.largest_holding,
            Figure::LargestRegion => self.largest_region,
            Figure::LargestSector => self.largest_sector,
            Figure::OutsideBaseCurrency => self.outside_base_currency,
            Figure::EquityAboveTarget => self.equity_above_target,
            Figure::Volatility => self.volatility,
            Figure::Drawdown => self.drawdown,
        }
    }
}

/// A figure's value as it is written and its colour. The colour is read from the
/// written value, so a figure that displays exactly a line takes that line's
/// colour rather than reading green on its unshowable remainder.
fn coloured(value: Option<Decimal>, lines: Thresholds) -> (Option<Decimal>, String) {
    let rounded = value.map(|value| value.round_dp(PLACES));
    (rounded, level_of(rounded, lines).as_str().to_owned())
}

/// The unit a figure measures in.
fn unit_of(figure: Figure) -> &'static str {
    if figure == Figure::EquityAboveTarget {
        "percentage_points"
    } else {
        "percent"
    }
}

/// The largest share one instrument holds, summed over the accounts holding it.
fn largest_holding(holdings: &[HoldingValue]) -> Option<Decimal> {
    let mut by_instrument: BTreeMap<i64, Decimal> = BTreeMap::new();
    for row in holdings {
        *by_instrument.entry(row.instrument_id).or_default() += row.weight_percent;
    }
    by_instrument
        .into_values()
        .max()
        .filter(|weight| !weight.is_zero())
}

/// The largest share of `buckets`, skipping `unknown`: a holding with no
/// breakdown must not turn a sector red on its own.
fn largest_of(buckets: &[exposure::BucketView]) -> Option<Decimal> {
    buckets
        .iter()
        .filter(|bucket| bucket.key != UNKNOWN)
        .filter_map(|bucket| bucket.percent.parse::<Decimal>().ok())
        .max()
}

/// The largest share of a named region. `unknown` and `global` are left out: a
/// region figure measures concentration on one area, and neither a holding
/// nobody broke down, nor cash, nor a world fund is one.
fn largest_named_of(buckets: &[exposure::BucketView]) -> Option<Decimal> {
    buckets
        .iter()
        .filter(|bucket| bucket.key != UNKNOWN && bucket.key != GLOBAL)
        .filter_map(|bucket| bucket.percent.parse::<Decimal>().ok())
        .max()
}

/// The share of the book outside `base`, with `unknown` counted outside since
/// it is not the base currency.
fn outside_share(map: &exposure::ExposureView, base: &str) -> Option<Decimal> {
    if map.currencies.is_empty() {
        return None;
    }
    let base_share: Decimal = map
        .currencies
        .iter()
        .filter(|bucket| bucket.key == base)
        .filter_map(|bucket| bucket.percent.parse::<Decimal>().ok())
        .sum();
    Some((Decimal::ONE_HUNDRED - base_share).max(Decimal::ZERO))
}

/// How far the equity share sits above its target, in percentage points. With no
/// target, or no equity, there is nothing to measure.
fn equity_above_target(map: &exposure::ExposureView, target: Option<&Decimal>) -> Option<Decimal> {
    let target = target?;
    let equity = map
        .asset_classes
        .iter()
        .find(|bucket| bucket.key == "equity")
        .and_then(|bucket| bucket.percent.parse::<Decimal>().ok())?;
    Some((equity - target).max(Decimal::ZERO))
}

/// The flow-adjusted day-on-day returns of `points` whose day is on or after
/// `since`: how the value moved on its own money, so a deposit is not read as a
/// return. The series is one point per calendar day, so a weekend carries the
/// Friday value and reads a zero return.
///
/// A day that starts at or below zero is skipped, as the time-weighted return
/// skips it: a share of an overdrawn book is not a return. A day that ends at or
/// below zero is a complete loss, and the return is held there so the index the
/// drawdown walks can never turn negative.
fn returns(points: &[Point], since: Date) -> Vec<f64> {
    points
        .windows(2)
        .filter(|pair| pair[1].date >= since)
        .filter(|pair| pair[0].value > Decimal::ZERO)
        .filter_map(|pair| {
            let start = pair[0].value.to_f64()?;
            let end = (pair[1].value - pair[1].flow).to_f64()?;
            Some((end / start - 1.0).max(-1.0))
        })
        .collect()
}

/// The annualised volatility of the last year's calendar-day returns, over the
/// year's 365 days; `None` when fewer than two returns are known.
fn volatility(points: &[Point], today: Date) -> Option<Decimal> {
    let year_ago = today.checked_sub(Span::new().years(1)).unwrap_or(today);
    let series = returns(points, year_ago);
    if series.len() < MIN_RETURNS {
        return None;
    }
    let count = series.len().to_f64()?;
    let mean = series.iter().sum::<f64>() / count;
    let variance = series
        .iter()
        .map(|value| (value - mean).powi(2))
        .sum::<f64>()
        / (count - 1.0);
    let annual = variance.max(0.0).sqrt() * DAYS_PER_YEAR.sqrt();
    percent(annual)
}

/// The largest fall from a peak of the flow-adjusted value index over the
/// window, in percent of the peak.
fn drawdown(points: &[Point], since: Date) -> Option<Decimal> {
    let mut index = 1.0f64;
    let mut peak = index;
    let mut worst = 0.0f64;
    let series = returns(points, since);
    for change in &series {
        index *= 1.0 + change;
        peak = peak.max(index);
        if peak > 0.0 {
            worst = worst.max((peak - index) / peak);
        }
    }
    (!series.is_empty()).then(|| percent(worst)).flatten()
}

/// A fraction as a percent, rounded to [`PLACES`].
fn percent(fraction: f64) -> Option<Decimal> {
    Decimal::from_f64(fraction * 100.0).map(|value| value.round_dp(PLACES))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A day of the value series.
    fn point(day: &str, value: &str, flow: &str) -> Point {
        Point {
            date: day.parse().expect("a date"),
            value: value.parse().expect("a value"),
            flow: flow.parse().expect("a flow"),
        }
    }

    #[test]
    fn a_deposit_is_not_a_return() {
        // The book gains 500 from a deposit on the second day and 60 from the
        // market on the third, so the returns are 0 and 10%, never 500%.
        let points = [
            point("2026-01-01", "100", "0"),
            point("2026-01-02", "600", "500"),
            point("2026-01-03", "660", "0"),
        ];

        let series = returns(&points, "2025-12-01".parse().expect("a date"));

        assert_eq!(series.len(), 2);
        assert!(series[0].abs() < 1e-12, "the deposit day read {series:?}");
        assert!((series[1] - 0.1).abs() < 1e-12, "the market day {series:?}");
    }

    #[test]
    fn the_colour_is_read_from_the_value_as_written() {
        let lines = Figure::LargestHolding.defaults();

        // 19.99999 is written as 20, which is the amber line itself.
        let (value, level) = coloured(Some("19.99999".parse().expect("decimal")), lines);
        assert_eq!(value, Some("20".parse().expect("decimal")));
        assert_eq!(level, "amber");
        // 19.9999 stays below the line, written or not.
        let (_, level) = coloured(Some("19.9999".parse().expect("decimal")), lines);
        assert_eq!(level, "green");
        // Nothing to measure reads no value and green.
        let (value, level) = coloured(None, lines);
        assert_eq!(value, None);
        assert_eq!(level, "green");
    }

    #[test]
    fn an_overdrawn_book_reads_no_share_and_a_wipe_out_is_a_complete_fall() {
        // A day that starts in debt has no share to measure: nothing is read.
        let overdrawn = [
            point("2026-01-01", "-50", "0"),
            point("2026-01-02", "-120", "0"),
        ];
        assert_eq!(
            returns(&overdrawn, "2025-12-01".parse().expect("a date")),
            Vec::<f64>::new()
        );

        // A day that ends in debt is a complete loss, not a gain and not a
        // negative index for the next day to multiply.
        let wiped = [
            point("2026-01-01", "100", "0"),
            point("2026-01-02", "-20", "0"),
        ];
        assert_eq!(
            returns(&wiped, "2025-12-01".parse().expect("a date")),
            vec![-1.0]
        );
        assert_eq!(
            drawdown(&wiped, "2025-12-01".parse().expect("a date")),
            Some("100".parse().expect("decimal"))
        );
    }

    #[test]
    fn a_rise_then_a_fall_gives_the_fall_from_the_peak() {
        // 100 to 120 is a peak, then 90 is a quarter below it.
        let points = [
            point("2026-01-01", "100", "0"),
            point("2026-01-02", "120", "0"),
            point("2026-01-03", "90", "0"),
        ];

        let fall = drawdown(&points, "2025-12-01".parse().expect("a date"));

        assert_eq!(fall, Some("25".parse().expect("decimal")));
    }
}
