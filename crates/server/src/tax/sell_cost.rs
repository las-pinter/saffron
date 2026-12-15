//! What selling would cost over HTTP: a hypothetical sale at the run day's
//! price, read by the year's estimate as a stored sale would be.

use axum::{Json, extract::State};
use rust_decimal::Decimal;
use saffron_core::tax;
use saffron_db::{accounts, decimal, transactions};
use serde::{Deserialize, Serialize};

use super::build;
use crate::{
    error::{ApiError, ApiResult},
    portfolios::guard::PortfolioAccess,
    request::{PathParam, QueryParam},
    state::AppState,
};

/// The path of a sell-cost request: the instrument to sell.
#[derive(Debug, Deserialize)]
pub struct SellCostParams {
    instrument_id: i64,
}

/// Query of `GET /api/portfolios/{id}/instruments/{instrument_id}/sell-cost`.
#[derive(Debug, Deserialize)]
pub struct SellCostQuery {
    #[serde(default)]
    account_id: Option<String>,
    #[serde(default)]
    quantity: Option<String>,
    #[serde(default)]
    price: Option<String>,
    #[serde(default)]
    fee: Option<String>,
    #[serde(default)]
    other_capital_income: Option<String>,
}

/// What selling would cost: the sale as the estimate reads it, and what it does
/// to the year.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SellCostView {
    /// The ISO 4217 currency the figures are in.
    pub currency: String,
    /// The day the sale is priced for.
    pub day: String,
    /// The units sold.
    pub quantity: String,
    /// What one unit would fetch before the fee, in euro.
    pub price: String,
    /// The fee the sale would be charged.
    pub fee: String,
    /// The proceeds before the fee.
    pub gross: String,
    /// The actual cost of the units sold.
    pub actual_cost: String,
    /// The deemed acquisition cost of them.
    pub deemed_cost: String,
    /// The gain under the better deduction; negative for a loss.
    pub gain: String,
    /// Which deduction it takes.
    pub rule: String,
    /// The tax the sale would add to the year; negative when it lowers it.
    pub tax: String,
    /// The small-disposal room before this sale.
    pub room_before: String,
    /// The room left after it.
    pub room_after: String,
    /// Whether the 1,000 euro tests leave it out of the year.
    pub excluded: bool,
    /// The lots it would consume, oldest first.
    pub lots: Vec<SoldLotView>,
}

/// One lot a sale would consume.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoldLotView {
    /// The day it was acquired.
    pub acquired: String,
    /// The units taken from it.
    pub quantity: String,
    /// What one unit cost, fees included.
    pub unit_cost: String,
}

/// The sale a `SellCostQuery` asks for, its amounts still in the account's
/// currency.
struct SaleRequest {
    account: i64,
    quantity: Decimal,
    price: Decimal,
    fee: Decimal,
    other_capital_income: Decimal,
}

impl SellCostQuery {
    /// The sale the query asks for; the account, the quantity, and the price are
    /// required, the fee is optional, and no amount may be negative.
    fn sale(&self) -> ApiResult<SaleRequest> {
        let amount = |text: Option<&str>, name: &str| -> ApiResult<Decimal> {
            let text = text.ok_or_else(|| {
                ApiError::bad_request("invalid_sale", format!("{name} is required"))
            })?;
            decimal::from_text(text)
                .ok()
                .filter(|value| *value >= Decimal::ZERO)
                .ok_or_else(|| {
                    ApiError::bad_request(
                        "invalid_sale",
                        format!("{name} is not a non-negative amount"),
                    )
                })
        };
        let account = match self.account_id.as_deref() {
            Some(text) => text
                .parse::<i64>()
                .ok()
                .ok_or_else(|| ApiError::bad_request("invalid_sale", "account_id is not an id"))?,
            None => {
                return Err(ApiError::bad_request(
                    "invalid_sale",
                    "account_id is required",
                ));
            }
        };
        let quantity = amount(self.quantity.as_deref(), "the quantity")?;
        if quantity.is_zero() {
            return Err(ApiError::bad_request(
                "invalid_sale",
                "the quantity must be positive",
            ));
        }
        let price = amount(self.price.as_deref(), "the price")?;
        let fee = match self.fee.as_deref() {
            Some(text) => decimal::from_text(text)
                .ok()
                .filter(|fee| *fee >= Decimal::ZERO)
                .ok_or_else(|| {
                    ApiError::bad_request("invalid_sale", "the fee is not a non-negative amount")
                })?,
            None => Decimal::ZERO,
        };
        let other_capital_income = match self.other_capital_income.as_deref() {
            Some(text) => decimal::from_text(text)
                .ok()
                .filter(|amount| *amount >= Decimal::ZERO)
                .ok_or_else(|| {
                    ApiError::bad_request(
                        "invalid_other_income",
                        "the other capital income is not a non-negative amount",
                    )
                })?,
            None => Decimal::ZERO,
        };
        Ok(SaleRequest {
            account,
            quantity,
            price,
            fee,
            other_capital_income,
        })
    }
}

/// `GET /api/portfolios/{id}/instruments/{instrument_id}/sell-cost`: what
/// selling a number of units on the run day would cost in tax and fees.
pub async fn sell_cost(
    State(state): State<AppState>,
    access: PortfolioAccess,
    PathParam(params): PathParam<SellCostParams>,
    QueryParam(query): QueryParam<SellCostQuery>,
) -> ApiResult<Json<SellCostView>> {
    let SaleRequest {
        account,
        quantity,
        price,
        fee,
        other_capital_income: other,
    } = query.sale()?;
    let portfolio = &access.0.portfolio;
    let today = state
        .clock
        .now()
        .to_zoned_datetime(state.timezone.clone())
        .date();
    // The sale is priced for the run day, so the estimate must cover its year.
    let year = build::accepted_year(i32::from(today.year()))?;
    let stored = transactions::list(&state.pool, portfolio.id).await?;
    let accounts = accounts::list(&state.pool, portfolio.id).await?;
    let loaded = build::load(&state, stored, accounts, today).await?;
    let timezone = state.timezone.clone();
    let instrument = params.instrument_id;
    let (hypothetical, simulation) = tokio::task::spawn_blocking(move || {
        let hypothetical =
            build::hypothetical(&loaded, account, instrument, quantity, price, fee, today)?;
        let input = build::assemble(&loaded, year, &timezone)?;
        let simulation = tax::after_selling(
            &tax::Input {
                year,
                disposals: &input.sales,
                dividends: &input.dividends,
                ost: &input.ost,
                other_capital_income: other,
            },
            &hypothetical.sale,
        )
        .map_err(|error| ApiError::internal(format!("the simulation did not finish: {error}")))?;
        Ok::<_, ApiError>((hypothetical, simulation))
    })
    .await
    .map_err(|error| ApiError::internal(format!("the simulation did not finish: {error}")))??;
    Ok(Json(SellCostView {
        currency: build::TAX_CURRENCY.to_owned(),
        day: today.to_string(),
        quantity: decimal::to_text(hypothetical.sale.quantity),
        price: decimal::to_text(hypothetical.unit_price.round_dp(2)),
        fee: decimal::to_text(simulation.sale.fee),
        gross: decimal::to_text(simulation.sale.gross),
        actual_cost: decimal::to_text(simulation.sale.actual_cost),
        deemed_cost: decimal::to_text(simulation.sale.deemed_cost),
        gain: decimal::to_text(simulation.sale.gain),
        rule: super::rule_name(simulation.sale.rule).to_owned(),
        tax: decimal::to_text(simulation.tax),
        room_before: decimal::to_text(simulation.room_before),
        room_after: decimal::to_text(simulation.room_after),
        excluded: simulation.excluded,
        lots: hypothetical
            .sale
            .lots
            .iter()
            .map(|lot| SoldLotView {
                acquired: lot.acquired.to_string(),
                quantity: decimal::to_text(lot.quantity),
                unit_cost: decimal::to_text(lot.unit_cost),
            })
            .collect(),
    }))
}
