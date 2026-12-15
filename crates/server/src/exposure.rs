//! The exposure map: where a portfolio's money sits by asset class, region,
//! sector, and currency, and which companies it holds through its funds.
//!
//! Every holding's value is spread by its breakdown. A fund with no weights
//! counts whole in its own asset class and region and is listed as not broken
//! down; a holding's region falls back to the region it is classified as, and a
//! sector or a fund's currency with no weights reads `unknown`.

use std::collections::BTreeMap;

use axum::{Json, extract::State};
use jiff::Span;
use rust_decimal::Decimal;
use saffron_db::{breakdown, decimal, instruments, portfolios::Portfolio, transactions};
use serde::{Deserialize, Serialize};

use crate::{
    error::{ApiError, ApiResult},
    instruments as instrument_helpers, performance,
    portfolios::guard::PortfolioAccess,
    state::AppState,
};

/// The key a dimension uses when the holding has no weights for it.
pub const UNKNOWN: &str = "unknown";
/// The region cash, and a holding spread over the whole world, sits in.
pub const GLOBAL: &str = "global";
/// How many companies the look-through lists.
pub const TOP_COMPANIES: usize = 15;
/// A percent keeps four decimals.
const PLACES: u32 = 4;

/// One slice of the map.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BucketView {
    /// The asset class, region, sector, or currency.
    pub key: String,
    /// Its share of the holdings' value, in percent.
    pub percent: String,
}

/// A company held through a fund.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompanyView {
    /// The company's name.
    pub name: String,
    /// Its share of the holdings' value, in percent.
    pub percent: String,
}

/// A fund whose weights are missing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotBrokenDownView {
    /// The instrument.
    pub instrument_id: i64,
    /// Its name.
    pub name: String,
    /// Its share of the holdings' value, in percent.
    pub percent: String,
}

/// The answer to `GET /api/portfolios/{id}/exposure`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExposureView {
    /// The ISO 4217 currency the values are in.
    pub base_currency: String,
    /// The portfolio's value that day, cash included, in the base currency.
    pub total: String,
    /// By asset class, largest first.
    pub asset_classes: Vec<BucketView>,
    /// By region, largest first.
    pub regions: Vec<BucketView>,
    /// By sector, largest first.
    pub sectors: Vec<BucketView>,
    /// By currency, largest first.
    pub currencies: Vec<BucketView>,
    /// The largest companies held through funds, largest first.
    pub companies: Vec<CompanyView>,
    /// Funds with no breakdown, largest first.
    pub not_broken_down: Vec<NotBrokenDownView>,
    /// Currencies whose cash had no exchange rate and was left out.
    pub unpriced_currencies: Vec<String>,
}

/// `GET /api/portfolios/{portfolio_id}/exposure`
pub async fn show(
    State(state): State<AppState>,
    access: PortfolioAccess,
) -> ApiResult<Json<ExposureView>> {
    Ok(Json(view(&state, &access.0.portfolio).await?))
}

/// The exposure map of `portfolio`.
///
/// It rebuilds the book for the day, the same report the positions endpoint
/// reads, then one instrument and one breakdown read per distinct holding.
pub(crate) async fn view(state: &AppState, portfolio: &Portfolio) -> ApiResult<ExposureView> {
    let today = state
        .clock
        .now()
        .to_zoned_datetime(state.timezone.clone())
        .date();
    let from = today.checked_sub(Span::new().days(1)).unwrap_or(today);
    let stored = transactions::list(&state.pool, portfolio.id).await?;
    let (report, _) = performance::report_of(state, portfolio, stored, from, today).await?;

    // One value per instrument: several accounts can hold the same one.
    let mut values: BTreeMap<i64, Decimal> = BTreeMap::new();
    for row in &report.holdings {
        *values.entry(row.instrument_id).or_default() += row.value;
    }
    let holdings: Decimal = values.values().copied().sum();
    // The day's portfolio value less what the priced holdings explain: the
    // priced cash. A cash balance with no rate is left out, as it is from that
    // value, and its currency is named in the answer.
    let total = report
        .points
        .last()
        .map_or(holdings, |point| point.value)
        .max(holdings);
    let cash = (total - holdings).max(Decimal::ZERO);

    let mut map = Map::default();
    for (instrument_id, value) in values {
        let instrument = instruments::get(&state.pool, instrument_id)
            .await?
            .ok_or_else(|| ApiError::internal("a holding names an unknown instrument"))?;
        let weights = breakdown::of(&state.pool, instrument_id).await?;
        map.add(&instrument, value, &weights, total);
    }
    map.add_cash(cash, &portfolio.base_currency, total);
    Ok(map.into_view(
        portfolio.base_currency.clone(),
        total,
        report.unpriced_currencies_at_end,
    ))
}

/// The running map: percents by dimension, in percent of the holdings' value.
#[derive(Debug, Default)]
struct Map {
    asset_classes: Buckets,
    regions: Buckets,
    sectors: Buckets,
    currencies: Buckets,
    companies: BTreeMap<String, Decimal>,
    not_broken_down: Vec<(Decimal, NotBrokenDownView)>,
}

/// A dimension's running weights, by key.
type Buckets = BTreeMap<String, Decimal>;

impl Map {
    /// Adds the portfolio's cash: its own asset class, the global region, and
    /// the portfolio's currency.
    fn add_cash(&mut self, cash: Decimal, currency: &str, total: Decimal) {
        if cash <= Decimal::ZERO || total.is_zero() {
            return;
        }
        let percent = (cash / total * Decimal::ONE_HUNDRED).round_dp(PLACES);
        add_to(&mut self.asset_classes, "cash".to_owned(), percent);
        add_to(&mut self.regions, GLOBAL.to_owned(), percent);
        add_to(&mut self.sectors, UNKNOWN.to_owned(), percent);
        add_to(&mut self.currencies, currency.to_owned(), percent);
    }

    /// Spreads one holding's `value` across the map.
    fn add(
        &mut self,
        instrument: &instruments::Instrument,
        value: Decimal,
        weights: &[breakdown::Weight],
        total: Decimal,
    ) {
        let share = |part: Decimal| {
            if total.is_zero() {
                Decimal::ZERO
            } else {
                (part / total * Decimal::ONE_HUNDRED).round_dp(PLACES)
            }
        };
        let percent = share(value);
        self.asset_classes
            .entry(instrument_helpers::asset_class_of(instrument))
            .and_modify(|sum| *sum += percent)
            .or_insert(percent);

        let spread = |dimension: breakdown::Dimension| -> Option<Vec<(String, Decimal)>> {
            let rows: Vec<(String, Decimal)> = weights
                .iter()
                .filter(|weight| weight.dimension == dimension)
                .map(|weight| (weight.key.clone(), weight.weight))
                .collect();
            (!rows.is_empty()).then_some(rows)
        };

        // A dimension with weights spreads by them; one without falls back to
        // the instrument's own key, exactly as a scan reads its keys.
        let region = instrument_helpers::region_of(instrument);
        let fallback = |dimension: breakdown::Dimension| {
            fallback_keys(&region, instrument.kind, &instrument.currency, dimension)
        };
        match spread(breakdown::Dimension::Region) {
            Some(rows) => spread_into(&mut self.regions, &rows, percent),
            None => {
                for key in fallback(breakdown::Dimension::Region) {
                    add_to(&mut self.regions, key, percent);
                }
            }
        }
        match spread(breakdown::Dimension::Sector) {
            Some(rows) => spread_into(&mut self.sectors, &rows, percent),
            None => {
                for key in fallback(breakdown::Dimension::Sector) {
                    add_to(&mut self.sectors, key, percent);
                }
            }
        }
        match spread(breakdown::Dimension::Currency) {
            Some(rows) => spread_into(&mut self.currencies, &rows, percent),
            None => {
                for key in fallback(breakdown::Dimension::Currency) {
                    add_to(&mut self.currencies, key, percent);
                }
            }
        }
        if let Some(rows) = spread(breakdown::Dimension::Holding) {
            // Look-through: only the named companies are listed; the rest of
            // the fund stays in the fund's own class and region.
            for (name, weight) in rows {
                let company = (percent * weight / Decimal::ONE_HUNDRED).round_dp(PLACES);
                self.companies
                    .entry(name)
                    .and_modify(|sum| *sum += company)
                    .or_insert(company);
            }
        }
        if is_fund(instrument) && weights.is_empty() {
            self.not_broken_down.push((
                percent,
                NotBrokenDownView {
                    instrument_id: instrument.id,
                    name: instrument.name.clone(),
                    percent: decimal::to_text(percent),
                },
            ));
        }
    }

    /// The sorted view the API answers with.
    fn into_view(
        self,
        base_currency: String,
        total: Decimal,
        unpriced_currencies: Vec<String>,
    ) -> ExposureView {
        let companies = sorted(self.companies)
            .into_iter()
            .take(TOP_COMPANIES)
            .map(|(name, percent)| CompanyView {
                name,
                percent: decimal::to_text(percent),
            })
            .collect();
        let mut not_broken_down = self.not_broken_down;
        not_broken_down.sort_by(|left, right| {
            right
                .0
                .cmp(&left.0)
                .then_with(|| left.1.name.cmp(&right.1.name))
        });
        ExposureView {
            base_currency,
            total: decimal::to_text(total.round_dp(2)),
            asset_classes: buckets(self.asset_classes),
            regions: buckets(self.regions),
            sectors: buckets(self.sectors),
            currencies: buckets(self.currencies),
            companies,
            unpriced_currencies,
            not_broken_down: not_broken_down.into_iter().map(|(_, view)| view).collect(),
        }
    }
}

/// The region, sector, and currency keys a holding's money is spread over, as
/// the map spreads it: a dimension with breakdown weights uses those keys, and
/// one without falls back to the instrument's own key.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HeldKeys {
    /// The regions.
    pub regions: Vec<String>,
    /// The sectors.
    pub sectors: Vec<String>,
    /// The currencies.
    pub currencies: Vec<String>,
}

impl HeldKeys {
    /// The keys for one holding.
    #[must_use]
    pub fn of(
        region: &str,
        kind: saffron_core::instrument::InstrumentKind,
        currency: &str,
        weights: &[breakdown::Weight],
    ) -> Self {
        let keys = |dimension: breakdown::Dimension| -> Vec<String> {
            let rows: Vec<String> = weights
                .iter()
                .filter(|weight| weight.dimension == dimension)
                .map(|weight| weight.key.clone())
                .collect();
            if rows.is_empty() {
                fallback_keys(region, kind, currency, dimension)
            } else {
                rows
            }
        };
        Self {
            regions: keys(breakdown::Dimension::Region),
            sectors: keys(breakdown::Dimension::Sector),
            currencies: keys(breakdown::Dimension::Currency),
        }
    }
}

/// The keys one dimension falls back to when a holding has no weights for it:
/// its classified region, `unknown` for a sector or a fund's currency, and a
/// stock's own currency.
fn fallback_keys(
    region: &str,
    kind: saffron_core::instrument::InstrumentKind,
    currency: &str,
    dimension: breakdown::Dimension,
) -> Vec<String> {
    use saffron_core::instrument::InstrumentKind;
    match dimension {
        breakdown::Dimension::Region => vec![region.to_owned()],
        breakdown::Dimension::Sector | breakdown::Dimension::Holding => {
            vec![UNKNOWN.to_owned()]
        }
        breakdown::Dimension::Currency
            if matches!(kind, InstrumentKind::Fund | InstrumentKind::Etf) =>
        {
            vec![UNKNOWN.to_owned()]
        }
        breakdown::Dimension::Currency => vec![currency.to_owned()],
    }
}

/// Adds `percent` to `key`.
fn add_to(buckets: &mut Buckets, key: String, percent: Decimal) {
    buckets
        .entry(key)
        .and_modify(|sum| *sum += percent)
        .or_insert(percent);
}

/// Spreads `percent` over `rows`, which are percent of the holding.
fn spread_into(buckets: &mut Buckets, rows: &[(String, Decimal)], percent: Decimal) {
    for (key, weight) in rows {
        add_to(
            buckets,
            key.clone(),
            (percent * weight / Decimal::ONE_HUNDRED).round_dp(PLACES),
        );
    }
}

/// Whether the instrument is a fund or an ETF.
fn is_fund(instrument: &instruments::Instrument) -> bool {
    matches!(
        instrument.kind,
        saffron_core::instrument::InstrumentKind::Fund
            | saffron_core::instrument::InstrumentKind::Etf
    )
}

/// A map's entries, largest first and ties by key.
fn sorted(buckets: Buckets) -> Vec<(String, Decimal)> {
    let mut rows: Vec<(String, Decimal)> = buckets.into_iter().collect();
    rows.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    rows
}

/// The buckets as the API shows them.
fn buckets(buckets: Buckets) -> Vec<BucketView> {
    sorted(buckets)
        .into_iter()
        .map(|(key, percent)| BucketView {
            key,
            percent: decimal::to_text(percent),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fund at `percent`.
    fn bare(percent: &str, name: &str) -> (Decimal, NotBrokenDownView) {
        let value = percent.parse().expect("decimal");
        (
            value,
            NotBrokenDownView {
                instrument_id: 1,
                name: name.to_owned(),
                percent: decimal::to_text(value),
            },
        )
    }

    #[test]
    fn the_not_broken_down_list_is_largest_by_value_not_by_text() {
        // The smaller share has the longer text, so a text sort would flip them.
        let map = Map {
            not_broken_down: vec![bare("9.1234", "Nine"), bare("100", "Hundred")],
            ..Map::default()
        };

        let view = map.into_view("EUR".to_owned(), Decimal::ONE_HUNDRED, Vec::new());

        let names: Vec<&str> = view
            .not_broken_down
            .iter()
            .map(|row| row.name.as_str())
            .collect();
        assert_eq!(names, ["Hundred", "Nine"]);
    }
}
