//! Portfolio positions over HTTP: every holding valued in the portfolio's own
//! currency, with its weight and the change against the previous close.

use std::collections::BTreeMap;

use axum::{Json, extract::State};
use jiff::Span;
use saffron_ai::prompt::HoldingLine;
use saffron_db::{decimal, instruments, portfolios::Portfolio, transactions};
use serde::{Deserialize, Serialize};

use crate::{
    book,
    error::{ApiError, ApiResult},
    performance,
    portfolios::guard::PortfolioAccess,
    prices::{self, PriceView},
    state::AppState,
};

/// The value of one holding in its portfolio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PositionView {
    /// The account it sits in.
    pub account_id: i64,
    /// The security.
    pub instrument_id: i64,
    /// Its name.
    pub instrument_name: String,
    /// The currency its prices are quoted in.
    pub instrument_currency: String,
    /// Units held.
    pub quantity: String,
    /// Its market value in the portfolio's currency.
    pub value: String,
    /// Its share of the portfolio's net value, in percent; when the net value
    /// is smaller than the holdings' value, its share of the holdings' value.
    pub weight_percent: String,
    /// The change against the previous close, in the portfolio's currency.
    pub day_change_value: Option<String>,
    /// The change against the previous close, in percent.
    pub day_change_percent: Option<String>,
    /// What the units cost, in the account's currency.
    pub cost_basis: String,
    /// Cost per unit, in the account's currency.
    pub average_cost: Option<String>,
    /// The account-currency value less the cost basis.
    pub unrealised: Option<String>,
    /// The account's currency, which the basis and unrealised figures are in.
    pub account_currency: String,
    /// The average cost converted to the price's currency, for the chart's line.
    pub average_cost_instrument: Option<String>,
    /// The latest price behind the value, when there is one.
    pub latest_price: Option<PriceView>,
}

/// Every holding of a portfolio at the last close.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PositionsView {
    /// The ISO 4217 currency the values are in.
    pub base_currency: String,
    /// The day the values are as of.
    pub as_of: String,
    /// The portfolio's value that day, in the base currency.
    pub total: String,
    /// Account cash at the close, in the base currency, when every cash
    /// balance has a rate.
    pub cash_value: Option<String>,
    /// The last day's value change, less that day's external flow.
    pub day_change_value: Option<String>,
    /// That change as a percent of the day before, when it had a value.
    pub day_change_percent: Option<String>,
    /// One row per account and instrument.
    pub positions: Vec<PositionView>,
    /// Instruments that had no price and counted as zero.
    pub unpriced_instruments: Vec<i64>,
    /// Currencies that had no rate and counted as zero.
    pub unpriced_currencies: Vec<String>,
}

/// `GET /api/portfolios/{portfolio_id}/positions`
pub async fn show(
    State(state): State<AppState>,
    access: PortfolioAccess,
) -> ApiResult<Json<PositionsView>> {
    Ok(Json(view(&state, &access.0.portfolio).await?))
}

/// The positions of `portfolio`, for the endpoint and the grounding tools.
pub(crate) async fn view(
    state: &AppState,
    portfolio: &saffron_db::portfolios::Portfolio,
) -> ApiResult<PositionsView> {
    let today = state
        .clock
        .now()
        .to_zoned_datetime(state.timezone.clone())
        .date();
    // The previous day's rates are what the day change is valued at.
    let from = today.checked_sub(Span::new().days(1)).unwrap_or(today);
    let stored = transactions::list(&state.pool, portfolio.id).await?;
    let (report, _) = performance::report_of(state, portfolio, stored, from, today).await?;
    let total = report
        .points
        .last()
        .map_or(rust_decimal::Decimal::ZERO, |point| point.value);

    let mut positions = Vec::with_capacity(report.holdings.len());
    for row in &report.holdings {
        let instrument = instruments::get(&state.pool, row.instrument_id)
            .await?
            .ok_or_else(|| ApiError::internal("a holding names an unknown instrument"))?;
        positions.push(PositionView {
            account_id: row.account_id,
            instrument_id: row.instrument_id,
            instrument_name: instrument.name.clone(),
            instrument_currency: instrument.currency.clone(),
            quantity: decimal::to_text(row.quantity),
            value: decimal::to_text(row.value),
            weight_percent: decimal::to_text(row.weight_percent),
            day_change_value: row.day_change_value.map(decimal::to_text),
            day_change_percent: row.day_change_percent.map(decimal::to_text),
            cost_basis: decimal::to_text(row.cost_basis),
            average_cost: row.average_cost.map(decimal::to_text),
            account_currency: row.account_currency.clone(),
            average_cost_instrument: row.average_cost_instrument.map(decimal::to_text),
            unrealised: row.unrealised.map(decimal::to_text),
            latest_price: prices::latest_view(state, &instrument).await?,
        });
    }

    let (day_change_value, day_change_percent) = performance::day_change(&report)
        .map_or((None, None), |(value, percent)| {
            (Some(decimal::to_text(value)), percent.map(decimal::to_text))
        });
    Ok(PositionsView {
        base_currency: portfolio.base_currency.clone(),
        as_of: today.to_string(),
        total: decimal::to_text(total),
        cash_value: report.cash_value.map(decimal::to_text),
        day_change_value,
        day_change_percent,
        positions,
        unpriced_instruments: report.unpriced_instruments_at_end,
        unpriced_currencies: report.unpriced_currencies_at_end,
    })
}

/// One prompt line per instrument the portfolio holds, added across accounts;
/// an instrument the report could not price is held without a value.
pub(crate) async fn holding_lines(
    state: &AppState,
    portfolio: &Portfolio,
) -> ApiResult<BTreeMap<i64, HoldingLine>> {
    let view = view(state, portfolio).await?;
    lines_of(state, portfolio, &view).await
}

/// The prompt lines of a portfolio in name order, read from its own view.
pub(crate) async fn sorted_holding_lines(
    state: &AppState,
    portfolio: &Portfolio,
) -> ApiResult<Vec<HoldingLine>> {
    let view = view(state, portfolio).await?;
    sorted_lines(state, portfolio, &view).await
}

/// The prompt lines of `view` in name order, for a prompt with one fixed block.
pub(crate) async fn sorted_lines(
    state: &AppState,
    portfolio: &Portfolio,
    view: &PositionsView,
) -> ApiResult<Vec<HoldingLine>> {
    let mut lines: Vec<HoldingLine> = lines_of(state, portfolio, view)
        .await?
        .into_values()
        .collect();
    lines.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(lines)
}

/// The prompt lines of `view`; the caller that already read the view uses this.
pub(crate) async fn lines_of(
    state: &AppState,
    portfolio: &Portfolio,
    view: &PositionsView,
) -> ApiResult<BTreeMap<i64, HoldingLine>> {
    let mut lines: BTreeMap<i64, HoldingLine> = BTreeMap::new();
    for position in &view.positions {
        let value = decimal::from_text(&position.value).ok();
        let weight = decimal::from_text(&position.weight_percent).ok();
        match lines.entry(position.instrument_id) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(HoldingLine {
                    name: position.instrument_name.clone(),
                    value,
                    weight,
                });
            }
            std::collections::btree_map::Entry::Occupied(mut entry) => {
                let line = entry.get_mut();
                line.value = line.value.zip(value).map(|(a, b)| a + b);
                line.weight = line.weight.zip(weight).map(|(a, b)| a + b);
            }
        }
    }
    // A held instrument the report could not price still belongs in the prompt.
    for account in book::holdings::load(state, portfolio.id).await? {
        for holding in account.holdings {
            if lines.contains_key(&holding.instrument_id)
                || !book::holdings::is_held(&holding.quantity)
            {
                continue;
            }
            let Some(instrument) = instruments::get(&state.pool, holding.instrument_id).await?
            else {
                continue;
            };
            lines.insert(
                holding.instrument_id,
                HoldingLine {
                    name: instrument.name,
                    value: None,
                    weight: None,
                },
            );
        }
    }
    Ok(lines)
}
