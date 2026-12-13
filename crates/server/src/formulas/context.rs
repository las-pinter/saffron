//! The values a formula sees.
//!
//! Both contexts are built from the API views (positions and a one-year
//! performance report), so a metric and an alert read the same numbers the
//! rest of the app shows.

use std::collections::{BTreeMap, BTreeSet};

use jiff::Span;
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use saffron_core::formula::{Context, Field, Function, Value};
use saffron_db::{accounts, decimal, instruments, portfolios::Portfolio, transactions};

use crate::{
    error::ApiResult,
    performance::{self, PerformanceView, ShareView},
    positions::{PositionView, PositionsView},
    state::AppState,
};

mod marks;
pub use marks::{Classification, Marks};

/// The performance window formula fields use: the same one year the drawdown
/// alert reads, so a metric and an alert agree.
pub const PERFORMANCE_DAYS: i64 = crate::alerts::evaluate::DRAWDOWN_DAYS;

/// One allocation share a formula function can read.
#[derive(Debug)]
struct ShareValue {
    key: String,
    weight: Decimal,
    drift: Option<Decimal>,
}

/// The portfolio-scope values a formula reads.
#[derive(Debug)]
pub struct PortfolioValues {
    base_currency: String,
    total_value: Option<Decimal>,
    cash_value: Option<Decimal>,
    day_change_value: Option<Decimal>,
    day_change_percent: Option<Decimal>,
    holdings_count: Decimal,
    twr_percent: Option<Decimal>,
    xirr_percent: Option<Decimal>,
    benchmark_percent: Option<Decimal>,
    benchmark_gap_pp: Option<Decimal>,
    allocation_available: bool,
    asset_class: Vec<ShareValue>,
    region: Vec<ShareValue>,
    top_weights: Vec<Decimal>,
}

impl PortfolioValues {
    /// Reads the documented fields from the two views.
    #[must_use]
    pub fn new(
        positions: &PositionsView,
        performance: &PerformanceView,
        cash_value: Option<Decimal>,
        holdings_count: Decimal,
    ) -> Self {
        // A gap means the view counted a holding or a currency as zero, so the
        // money fields it carries are partial. They answer `None` rather than a
        // plausible number.
        let prices_complete = positions.unpriced_instruments.is_empty();
        let rates_complete = positions.unpriced_currencies.is_empty();
        let complete = prices_complete && rates_complete;
        let performance_complete = performance.unpriced_instruments.is_empty()
            && performance.unpriced_currencies.is_empty();
        let twr_percent = performance
            .twr_percent
            .as_deref()
            .and_then(number)
            .filter(|_| performance_complete);
        // The benchmark series has its own instruments, so a portfolio gap
        // does not invalidate it; the engine already answers `None` when the
        // benchmark itself cannot be computed.
        let benchmark_percent = performance.benchmark_percent.as_deref().and_then(number);
        Self {
            base_currency: positions.base_currency.clone(),
            total_value: number(&positions.total).filter(|_| complete),
            // The report answered `None` when a cash balance has no rate, so a
            // gap on a held instrument does not hide the cash.
            cash_value,
            // The change compares two daily totals. A gap at either end —
            // including a holding priced for the first time today — makes it
            // a phantom move, so it needs the range to be complete.
            day_change_value: positions
                .day_change_value
                .as_deref()
                .and_then(number)
                .filter(|_| performance_complete),
            day_change_percent: positions
                .day_change_percent
                .as_deref()
                .and_then(number)
                .filter(|_| performance_complete),
            holdings_count,
            twr_percent,
            xirr_percent: performance
                .xirr_percent
                .as_deref()
                .and_then(number)
                .filter(|_| performance_complete),
            benchmark_percent,
            benchmark_gap_pp: twr_percent
                .zip(benchmark_percent)
                .map(|(twr, benchmark)| twr - benchmark),
            allocation_available: complete,
            asset_class: shares(&performance.allocation.asset_class),
            region: shares(&performance.allocation.region),
            top_weights: top_weights(positions),
        }
    }

    fn max_weight(&self) -> Decimal {
        self.top_weights.first().copied().unwrap_or_default()
    }

    fn top_weight(&self, count: Decimal) -> Decimal {
        if count <= Decimal::ZERO {
            return Decimal::ZERO;
        }
        let count = count.to_u64().map_or(usize::MAX, |count| {
            usize::try_from(count).unwrap_or(usize::MAX)
        });
        self.top_weights.iter().take(count).copied().sum()
    }
}

impl Context for PortfolioValues {
    fn field(&self, field: Field) -> Option<Value> {
        let number = match field {
            Field::PortfolioTotalValue => self.total_value?,
            Field::PortfolioCashValue => self.cash_value?,
            Field::PortfolioInvestedValue => self.total_value?.checked_sub(self.cash_value?)?,
            Field::PortfolioDayChangeValue => self.day_change_value?,
            Field::PortfolioDayChangePercent => self.day_change_percent?,
            Field::PortfolioHoldingsCount => self.holdings_count,
            Field::PortfolioTwrPercent => self.twr_percent?,
            Field::PortfolioXirrPercent => self.xirr_percent?,
            Field::PortfolioBenchmarkPercent => self.benchmark_percent?,
            Field::PortfolioBenchmarkGapPp => self.benchmark_gap_pp?,
            Field::PortfolioBaseCurrency => {
                return Some(Value::Text(self.base_currency.clone()));
            }
            _ => return None,
        };
        Some(Value::Number(number))
    }

    fn portfolio(&self, function: Function, args: &[Value]) -> Option<Value> {
        if !self.allocation_available {
            return None;
        }
        match function {
            Function::AssetClassWeight => {
                let share = find(&self.asset_class, text(args)?);
                Some(Value::Number(
                    share.map_or(Decimal::ZERO, |share| share.weight),
                ))
            }
            Function::RegionWeight => {
                let share = find(&self.region, text(args)?);
                Some(Value::Number(
                    share.map_or(Decimal::ZERO, |share| share.weight),
                ))
            }
            Function::AssetClassDrift => {
                Some(Value::Number(find(&self.asset_class, text(args)?)?.drift?))
            }
            Function::RegionDrift => Some(Value::Number(find(&self.region, text(args)?)?.drift?)),
            Function::MaxWeight => Some(Value::Number(self.max_weight())),
            Function::TopWeight => match args.first()? {
                Value::Number(count) => Some(Value::Number(self.top_weight(*count))),
                _ => None,
            },
            _ => None,
        }
    }
}

/// The holding-scope values a formula reads.
#[derive(Debug)]
pub struct HoldingValues {
    value_base: Option<Decimal>,
    weight_percent: Option<Decimal>,
    day_change_value_base: Option<Decimal>,
    day_change_percent: Option<Decimal>,
    quantity: Option<Decimal>,
    unrealised_percent: Option<Decimal>,
    cost_basis_account: Option<Decimal>,
    average_cost_account: Option<Decimal>,
    unrealised_account: Option<Decimal>,
    average_cost_instrument: Option<Decimal>,
    latest_price: Option<Decimal>,
    account_currency: String,
    instrument_currency: String,
    instrument_kind: String,
    asset_class: String,
    region: String,
    fall_from_peak_percent: Option<Decimal>,
    /// `None` when the marks were not read, so a missing read never reads as
    /// "not broken".
    reason_broken: Option<bool>,
}

impl HoldingValues {
    /// Reads the documented fields from one position and its classification.
    ///
    /// The weight is a share of the view's total, or of the holdings' value
    /// when that is greater, so it is unavailable when a holding or a currency
    /// in that total could not be valued.
    #[must_use]
    pub fn new(
        positions: &PositionsView,
        position: &PositionView,
        class: Classification<'_>,
        marks: Option<&Marks>,
    ) -> Self {
        let complete =
            positions.unpriced_instruments.is_empty() && positions.unpriced_currencies.is_empty();
        let cost_basis = number(&position.cost_basis);
        let unrealised = position.unrealised.as_deref().and_then(number);
        Self {
            value_base: number(&position.value),
            weight_percent: number(&position.weight_percent).filter(|_| complete),
            day_change_value_base: position.day_change_value.as_deref().and_then(number),
            day_change_percent: position.day_change_percent.as_deref().and_then(number),
            quantity: number(&position.quantity),
            unrealised_percent: cost_basis
                .filter(|basis| *basis > Decimal::ZERO)
                .zip(unrealised)
                .and_then(|(basis, unrealised)| {
                    unrealised
                        .checked_div(basis)?
                        .checked_mul(Decimal::from(100))
                }),
            cost_basis_account: cost_basis,
            average_cost_account: position.average_cost.as_deref().and_then(number),
            unrealised_account: unrealised,
            average_cost_instrument: position.average_cost_instrument.as_deref().and_then(number),
            latest_price: position
                .latest_price
                .as_ref()
                .and_then(|price| number(&price.close)),
            account_currency: position.account_currency.clone(),
            instrument_currency: position.instrument_currency.clone(),
            instrument_kind: class.kind.to_owned(),
            asset_class: class.asset_class.to_owned(),
            region: class.region.to_owned(),
            fall_from_peak_percent: marks.and_then(|marks| marks.fall(position.instrument_id)),
            reason_broken: marks.map(|marks| marks.broken(position.instrument_id)),
        }
    }

    /// A held position without a price: only the book's own fields are known,
    /// so every price-derived value is unavailable.
    #[must_use]
    pub fn unpriced(
        holding: &crate::book::holdings::HoldingView,
        account_currency: &str,
        instrument_currency: &str,
        class: Classification<'_>,
        latest_price: Option<Decimal>,
        marks: Option<&Marks>,
    ) -> Self {
        Self {
            value_base: None,
            weight_percent: None,
            day_change_value_base: None,
            day_change_percent: None,
            quantity: number(&holding.quantity),
            unrealised_percent: None,
            cost_basis_account: number(&holding.cost_basis),
            average_cost_account: holding.average_cost.as_deref().and_then(number),
            unrealised_account: None,
            average_cost_instrument: None,
            latest_price,
            account_currency: account_currency.to_owned(),
            instrument_currency: instrument_currency.to_owned(),
            instrument_kind: class.kind.to_owned(),
            asset_class: class.asset_class.to_owned(),
            region: class.region.to_owned(),
            fall_from_peak_percent: marks.and_then(|marks| marks.fall(holding.instrument_id)),
            reason_broken: marks.map(|marks| marks.broken(holding.instrument_id)),
        }
    }
}

impl Context for HoldingValues {
    fn field(&self, field: Field) -> Option<Value> {
        let number = match field {
            Field::HoldingValueBase => self.value_base?,
            Field::HoldingWeightPercent => self.weight_percent?,
            Field::HoldingDayChangeValueBase => self.day_change_value_base?,
            Field::HoldingDayChangePercent => self.day_change_percent?,
            Field::HoldingQuantity => self.quantity?,
            Field::HoldingUnrealisedPercent => self.unrealised_percent?,
            Field::HoldingCostBasisAccount => self.cost_basis_account?,
            Field::HoldingAverageCostAccount => self.average_cost_account?,
            Field::HoldingUnrealisedAccount => self.unrealised_account?,
            Field::HoldingAverageCostInstrument => self.average_cost_instrument?,
            Field::HoldingLatestPrice => self.latest_price?,
            Field::HoldingAccountCurrency => {
                return Some(Value::Text(self.account_currency.clone()));
            }
            Field::HoldingInstrumentCurrency => {
                return Some(Value::Text(self.instrument_currency.clone()));
            }
            Field::HoldingInstrumentKind => {
                return Some(Value::Text(self.instrument_kind.clone()));
            }
            Field::HoldingAssetClass => return Some(Value::Text(self.asset_class.clone())),
            Field::HoldingRegion => return Some(Value::Text(self.region.clone())),
            Field::HoldingReasonBroken => return Some(Value::Boolean(self.reason_broken?)),
            Field::HoldingFallFromPeakPercent => self.fall_from_peak_percent?,
            _ => return None,
        };
        Some(Value::Number(number))
    }

    fn portfolio(&self, _function: Function, _args: &[Value]) -> Option<Value> {
        None
    }
}

/// One position's holding-scope values.
#[derive(Debug)]
pub struct HoldingContext {
    /// The account it sits in.
    pub account_id: i64,
    /// The security.
    pub instrument_id: i64,
    /// The values a holding formula reads.
    pub values: HoldingValues,
}

/// Everything one formula request reads: the portfolio values and each
/// holding's values, built from one positions view and one year's report.
#[derive(Debug)]
pub struct Contexts {
    /// The portfolio-scope values.
    pub portfolio: PortfolioValues,
    /// One row per position. A held instrument the report could not price
    /// still appears, with its price-derived fields unavailable.
    pub holdings: Vec<HoldingContext>,
}

/// Builds the portfolio and holding contexts for `portfolio`.
///
/// `read_marks` reads the five-year closes and the holding reasons, which only
/// a holding formula can read; a portfolio-only read skips both queries.
pub async fn contexts(
    state: &AppState,
    portfolio: &Portfolio,
    read_marks: bool,
) -> ApiResult<Contexts> {
    let today = state
        .clock
        .now()
        .to_zoned_datetime(state.timezone.clone())
        .date();
    let from = today
        .checked_sub(Span::new().days(PERFORMANCE_DAYS))
        .unwrap_or(today);
    let stored = transactions::list(&state.pool, portfolio.id).await?;
    let (report, benchmark) =
        performance::report_of(state, portfolio, stored.clone(), from, today).await?;
    let cash_value = report.cash_value;
    let performance = performance::view(&report, benchmark, from, today, &portfolio.base_currency);
    let positions = crate::positions::view(state, portfolio).await?;

    // The book as of today: the positions view drops a held instrument whose
    // price or rate is missing, and the full book would include a transaction
    // dated in the future. This is the one as-of date both loops share.
    let as_of: Vec<transactions::Transaction> =
        stored.into_iter().filter(|row| row.date <= today).collect();
    let accounts = accounts::list(&state.pool, portfolio.id).await?;
    let book = crate::book::holdings::build(&accounts, &as_of)?;

    let summaries = instruments::summaries(&state.pool).await?;
    let by_id: BTreeMap<i64, &instruments::Summary> = summaries
        .iter()
        .map(|summary| (summary.id, summary))
        .collect();
    let latest_prices = rate_only_prices(state, &positions, &book).await?;
    let held = held_ids(&book);
    let marks = if read_marks {
        Some(marks::read(state, portfolio.id, &held, today).await?)
    } else {
        None
    };
    Ok(Contexts {
        portfolio: PortfolioValues::new(
            &positions,
            &performance,
            cash_value,
            Decimal::from(u64::try_from(held.len()).unwrap_or(u64::MAX)),
        ),
        holdings: holding_rows(&positions, &book, &by_id, &latest_prices, marks.as_ref()),
    })
}

fn holding_rows(
    positions: &PositionsView,
    book: &[crate::book::holdings::AccountHoldings],
    by_id: &BTreeMap<i64, &instruments::Summary>,
    latest_prices: &BTreeMap<i64, Decimal>,
    marks: Option<&Marks>,
) -> Vec<HoldingContext> {
    let mut rows = Vec::new();
    let mut seen = BTreeSet::new();
    for position in &positions.positions {
        seen.insert((position.account_id, position.instrument_id));
        rows.push(HoldingContext {
            account_id: position.account_id,
            instrument_id: position.instrument_id,
            values: holding_of(
                positions,
                position,
                by_id.get(&position.instrument_id).copied(),
                marks,
            ),
        });
    }
    for account in book {
        for holding in &account.holdings {
            if !crate::book::holdings::is_held(&holding.quantity)
                || !seen.insert((account.account_id, holding.instrument_id))
            {
                continue;
            }
            let Some(summary) = by_id.get(&holding.instrument_id) else {
                continue;
            };
            let info = performance::classification(summary);
            rows.push(HoldingContext {
                account_id: account.account_id,
                instrument_id: holding.instrument_id,
                values: HoldingValues::unpriced(
                    holding,
                    &account.currency,
                    &summary.currency,
                    Classification {
                        kind: summary.kind.as_str(),
                        asset_class: &info.asset_class,
                        region: &info.region,
                    },
                    latest_prices.get(&holding.instrument_id).copied(),
                    marks,
                ),
            });
        }
    }
    rows
}

fn holding_of(
    positions: &PositionsView,
    position: &PositionView,
    summary: Option<&instruments::Summary>,
    marks: Option<&Marks>,
) -> HoldingValues {
    let Some(summary) = summary else {
        return HoldingValues::new(
            positions,
            position,
            Classification {
                kind: "other",
                asset_class: "other",
                region: "other",
            },
            marks,
        );
    };
    let info = performance::classification(summary);
    HoldingValues::new(
        positions,
        position,
        Classification {
            kind: summary.kind.as_str(),
            asset_class: &info.asset_class,
            region: &info.region,
        },
        marks,
    )
}

/// The latest price of a held instrument the view dropped only because a
/// rate is missing. `latest_price` is in the instrument's currency and needs
/// no conversion, so the field keeps its value.
async fn rate_only_prices(
    state: &AppState,
    positions: &PositionsView,
    book: &[crate::book::holdings::AccountHoldings],
) -> ApiResult<BTreeMap<i64, Decimal>> {
    let valued: BTreeSet<i64> = positions
        .positions
        .iter()
        .map(|position| position.instrument_id)
        .collect();
    let unpriced: BTreeSet<i64> = positions.unpriced_instruments.iter().copied().collect();
    let held: BTreeSet<i64> = book
        .iter()
        .flat_map(|account| &account.holdings)
        .map(|holding| holding.instrument_id)
        .collect();
    let mut prices = BTreeMap::new();
    for id in held {
        if valued.contains(&id) || unpriced.contains(&id) {
            continue;
        }
        let Some(instrument) = instruments::get(&state.pool, id).await? else {
            continue;
        };
        let Some(view) = crate::prices::latest_view(state, &instrument).await? else {
            continue;
        };
        if let Some(close) = number(&view.close) {
            prices.insert(id, close);
        }
    }
    Ok(prices)
}

/// The distinct instruments the book holds, whatever their price.
fn held_ids(book: &[crate::book::holdings::AccountHoldings]) -> BTreeSet<i64> {
    book.iter()
        .flat_map(|account| &account.holdings)
        .filter(|holding| crate::book::holdings::is_held(&holding.quantity))
        .map(|holding| holding.instrument_id)
        .collect()
}

fn number(text: &str) -> Option<Decimal> {
    decimal::from_text(text).ok()
}

fn text(args: &[Value]) -> Option<&str> {
    match args.first()? {
        Value::Text(value) => Some(value),
        _ => None,
    }
}

fn find<'a>(shares: &'a [ShareValue], key: &str) -> Option<&'a ShareValue> {
    shares.iter().find(|share| share.key == key)
}

fn shares(shares: &[ShareView]) -> Vec<ShareValue> {
    shares
        .iter()
        .filter_map(|share| {
            Some(ShareValue {
                key: share.key.clone(),
                weight: number(&share.weight_percent)?,
                drift: share.drift_pp.as_deref().and_then(number),
            })
        })
        .collect()
}

fn top_weights(positions: &PositionsView) -> Vec<Decimal> {
    let mut by_instrument: BTreeMap<i64, Decimal> = BTreeMap::new();
    for position in &positions.positions {
        if let Some(weight) = number(&position.weight_percent) {
            *by_instrument.entry(position.instrument_id).or_default() += weight;
        }
    }
    let mut weights: Vec<Decimal> = by_instrument.into_values().collect();
    weights.sort_unstable_by(|left, right| right.cmp(left));
    weights
}

#[cfg(test)]
mod tests;
