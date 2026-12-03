//! The Finnish tax estimate over HTTP: one year's capital income from the book.
//!
//! The tax is computed in euro, so every event is converted to EUR at its own
//! day's ECB rate whatever the portfolio's base currency. The equity savings account
//! needs its fair value just before each withdrawal, so the route marks the
//! account to the day's closes and refuses the estimate when a price is missing.

mod build;

use std::collections::BTreeMap;

use axum::{Json, extract::State};
use rust_decimal::Decimal;
use saffron_core::tax::{self, DividendSource, OstKind};
use saffron_db::{accounts, decimal, transactions};
use serde::{Deserialize, Serialize};

use crate::{
    error::{ApiError, ApiResult},
    portfolios::guard::PortfolioAccess,
    request::QueryParam,
    state::AppState,
};

/// Query of `GET /api/portfolios/{portfolio_id}/tax`.
#[derive(Debug, Deserialize)]
pub struct TaxQuery {
    #[serde(default)]
    year: Option<String>,
    #[serde(default)]
    other_capital_income: Option<String>,
}

/// The year's tax estimate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaxView {
    /// The tax year.
    pub year: i32,
    /// The first year whose rules the estimate applies.
    pub rules_year: i32,
    /// The last year the estimate accepts.
    pub last_year: i32,
    /// The ISO 4217 currency the figures are in.
    pub currency: String,
    /// The other capital income the caller named.
    pub other_capital_income: String,
    /// The sales, oldest first.
    pub sales: Vec<SaleView>,
    /// The dividends and distributions, oldest first.
    pub dividends: Vec<DividendView>,
    /// The equity savings account events, oldest first.
    pub ost: Vec<OstView>,
    /// Losses carried in from the five earlier years.
    pub loss_carry_in: String,
    /// The gains the year counts.
    pub gains: String,
    /// The losses the year makes available to deduct.
    pub losses: String,
    /// What the gains and losses absorb.
    pub offset: String,
    /// What carries to the next years.
    pub loss_carry_out: String,
    /// The taxable capital income after losses.
    pub taxable_income: String,
    /// The tax on the year's capital income.
    pub tax: String,
    /// The tax already withheld on the year's income.
    pub withheld: String,
    /// The tax still to pay, or a refund when negative.
    pub due: String,
    /// What the estimate could not include, or read as an assumption.
    pub notices: Vec<String>,
}

/// One sale.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaleView {
    /// The stored transaction.
    pub transaction_id: i64,
    /// The security sold.
    pub instrument_id: i64,
    /// The security's symbol, when the installation knows one.
    pub instrument: Option<String>,
    /// The day of the sale.
    pub date: String,
    /// What the sale was worth before its fee.
    pub gross: String,
    /// The fee the sale was charged.
    pub fee: String,
    /// The actual cost of the units sold.
    pub actual_cost: String,
    /// The deemed acquisition cost of the units sold.
    pub deemed_cost: String,
    /// The gain under the better deduction.
    pub gain: String,
    /// Which deduction it took: `actual`, `deemed`, or `mixed`.
    pub rule: String,
    /// What the year counts after the small-disposal tests.
    pub applied: String,
}

/// One dividend or distribution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DividendView {
    /// The day it was paid.
    pub date: String,
    /// The gross amount.
    pub gross: String,
    /// The taxable share.
    pub taxable: String,
    /// What was withheld in Finland.
    pub withheld: String,
    /// Where it comes from: `finnish_listed`, `foreign_listed`, or `fund`.
    pub source: String,
}

/// One equity savings account event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OstView {
    /// The account.
    pub account_id: i64,
    /// The day it happened.
    pub date: String,
    /// `deposit`, `withdrawal`, or `close`.
    pub kind: String,
    /// The cash moved.
    pub amount: String,
    /// The fair value just before the event.
    pub fair_value: String,
    /// The taxable profit share.
    pub taxable: String,
    /// What the provider withheld.
    pub withheld: String,
    /// The loss a close realized.
    pub loss: String,
}

/// `GET /api/portfolios/{portfolio_id}/tax[?year=…][&other_capital_income=…]`
pub async fn show(
    State(state): State<AppState>,
    access: PortfolioAccess,
    QueryParam(query): QueryParam<TaxQuery>,
) -> ApiResult<Json<TaxView>> {
    Ok(Json(
        report_view(
            &state,
            &access.0.portfolio,
            query.year.as_deref(),
            query.other_capital_income.as_deref(),
        )
        .await?,
    ))
}

/// The estimate of `portfolio` for the query's year; other capital income only
/// places the 34% band and is not part of the book.
async fn report_view(
    state: &AppState,
    portfolio: &saffron_db::portfolios::Portfolio,
    year_text: Option<&str>,
    other_text: Option<&str>,
) -> ApiResult<TaxView> {
    let today = state
        .clock
        .now()
        .to_zoned_datetime(state.timezone.clone())
        .date();
    let year = match year_text {
        Some(text) => text
            .parse::<i32>()
            .ok()
            .filter(|year| (build::RULES_YEAR..=build::LAST_YEAR).contains(year))
            .ok_or_else(|| {
                ApiError::bad_request(
                    "invalid_year",
                    format!(
                        "the estimate applies the {} rules; the year must be {} through {}",
                        build::RULES_YEAR,
                        build::RULES_YEAR,
                        build::LAST_YEAR
                    ),
                )
            })?,
        None => i32::from(today.year()).clamp(build::RULES_YEAR, build::LAST_YEAR),
    };
    let other = match other_text {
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
    let cut = jiff::civil::Date::new(
        i16::try_from(year)
            .map_err(|_| ApiError::bad_request("invalid_year", "the year is out of range"))?,
        12,
        31,
    )
    .map_err(|error| ApiError::internal(format!("the tax year is not a date: {error}")))?;
    let stored = transactions::list(&state.pool, portfolio.id).await?;
    let accounts = accounts::list(&state.pool, portfolio.id).await?;
    let loaded = build::load(state, stored, accounts, cut.min(today)).await?;
    let names: BTreeMap<i64, String> = loaded
        .summaries
        .iter()
        .filter_map(|(id, summary)| summary.symbol.as_ref().map(|symbol| (*id, symbol.clone())))
        .collect();
    let timezone = state.timezone.clone();
    // The book walks and the marking are CPU work; keep them off the async worker.
    let (input, report) = tokio::task::spawn_blocking(move || {
        let input = build::assemble(&loaded, year, &timezone)?;
        let report = tax::report(&tax::Input {
            year,
            disposals: &input.sales,
            dividends: &input.dividends,
            ost: &input.ost,
            other_capital_income: other,
        })
        .map_err(|error| ApiError::internal(format!("the estimate did not finish: {error}")))?;
        Ok::<_, ApiError>((input, report))
    })
    .await
    .map_err(|error| ApiError::internal(format!("the estimate did not finish: {error}")))??;
    let mut notices = input.notices.clone();
    if report.contribution_over_limit {
        notices.push(build::contribution_notice());
    }
    Ok(view(&report, build::TAX_CURRENCY, &notices, &names))
}

/// The report as the API shows it.
fn view(
    report: &tax::Report,
    currency: &str,
    notices: &[String],
    names: &BTreeMap<i64, String>,
) -> TaxView {
    TaxView {
        year: report.year,
        rules_year: build::RULES_YEAR,
        last_year: build::LAST_YEAR,
        currency: currency.to_owned(),
        other_capital_income: decimal::to_text(report.other_capital_income),
        sales: report
            .sales
            .iter()
            .map(|sale| SaleView {
                transaction_id: sale.transaction_id,
                instrument_id: sale.instrument_id,
                instrument: names.get(&sale.instrument_id).cloned(),
                date: sale.date.to_string(),
                gross: decimal::to_text(sale.gross),
                fee: decimal::to_text(sale.fee),
                actual_cost: decimal::to_text(sale.actual_cost),
                deemed_cost: decimal::to_text(sale.deemed_cost),
                gain: decimal::to_text(sale.gain),
                rule: match sale.rule {
                    tax::Rule::Actual => "actual",
                    tax::Rule::Deemed => "deemed",
                    tax::Rule::Mixed => "mixed",
                }
                .to_owned(),
                applied: decimal::to_text(sale.applied),
            })
            .collect(),
        dividends: report
            .dividends
            .iter()
            .map(|dividend| DividendView {
                date: dividend.date.to_string(),
                gross: decimal::to_text(dividend.gross),
                taxable: decimal::to_text(dividend.taxable),
                withheld: decimal::to_text(dividend.withheld),
                source: match dividend.source {
                    DividendSource::FinnishListed => "finnish_listed",
                    DividendSource::ForeignListed => "foreign_listed",
                    DividendSource::Fund => "fund",
                }
                .to_owned(),
            })
            .collect(),
        ost: report
            .ost
            .iter()
            .map(|line| OstView {
                account_id: line.account_id,
                date: line.date.to_string(),
                kind: match line.kind {
                    OstKind::Deposit => "deposit",
                    OstKind::Withdrawal => "withdrawal",
                    OstKind::Close => "close",
                }
                .to_owned(),
                amount: decimal::to_text(line.amount),
                fair_value: decimal::to_text(line.fair_value),
                taxable: decimal::to_text(line.taxable),
                withheld: decimal::to_text(line.withheld),
                loss: decimal::to_text(line.loss),
            })
            .collect(),
        loss_carry_in: decimal::to_text(report.loss_carry_in),
        gains: decimal::to_text(report.gains),
        losses: decimal::to_text(report.losses),
        offset: decimal::to_text(report.offset),
        loss_carry_out: decimal::to_text(report.loss_carry_out),
        taxable_income: decimal::to_text(report.taxable_income),
        tax: decimal::to_text(report.tax),
        withheld: decimal::to_text(report.withheld),
        due: decimal::to_text(report.due),
        notices: notices.to_vec(),
    }
}
