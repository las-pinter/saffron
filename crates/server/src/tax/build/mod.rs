//! Builds the tax estimate's input from the stored book: the sales in euro,
//! the classified dividends, and the equity savings account events.

mod dividends;
mod market;
mod notices;
mod ost;

pub(super) use self::notices::contribution_notice;

use std::collections::{BTreeMap, HashMap};

use jiff::civil::Date;
use rust_decimal::Decimal;
use saffron_core::{
    book::{self, AccountKind},
    instrument::InstrumentKind,
    tax,
};
use saffron_db::{accounts, instruments, transactions};

use self::{
    market::{Quotes, Rates, missing_rate},
    ost::Valuation,
};
use crate::{
    book::{engine_accounts, engine_transactions},
    error::{ApiError, ApiResult},
    state::AppState,
};

/// The currency the Finnish tax is computed in.
pub(super) const TAX_CURRENCY: &str = "EUR";

/// The year whose rules the engine applies.
pub(super) const RULES_YEAR: i32 = 2026;

/// The last year the estimate accepts.
pub(super) const LAST_YEAR: i32 = 2100;

/// The refusal of a year the estimate's rules do not cover.
pub(super) fn year_outside_rules() -> ApiError {
    ApiError::bad_request(
        "invalid_year",
        format!(
            "the estimate applies the {RULES_YEAR} rules; the year must be {RULES_YEAR} through {LAST_YEAR}"
        ),
    )
}

/// `year`, refused when the estimate's rules do not cover it.
pub(super) fn accepted_year(year: i32) -> ApiResult<i32> {
    if (RULES_YEAR..=LAST_YEAR).contains(&year) {
        Ok(year)
    } else {
        Err(year_outside_rules())
    }
}

/// The estimate's input, in euro.
pub(super) struct Input {
    /// The sales, each converted at its own day's rate.
    pub sales: Vec<book::Disposal>,
    /// The dividends and distributions.
    pub dividends: Vec<tax::Dividend>,
    /// The equity savings account events.
    pub ost: Vec<tax::OstEvent>,
    /// What the estimate could not include, or read as an assumption.
    pub notices: Vec<String>,
}

/// The conversions every built event shares: the account, the instrument kind,
/// the ECB rates, and the year the report is for.
pub(super) struct Convert<'a> {
    pub(super) by_account: &'a BTreeMap<i64, &'a accounts::Account>,
    pub(super) kinds: &'a BTreeMap<i64, InstrumentKind>,
    pub(super) rates: &'a Rates,
    pub(super) base: &'a str,
    pub(super) year: i32,
}

/// Everything the estimate reads, loaded once off the async worker.
pub(super) struct Loaded {
    pub(super) stored: Vec<transactions::Transaction>,
    pub(super) accounts: Vec<accounts::Account>,
    pub(super) summaries: BTreeMap<i64, instruments::Summary>,
    pub(super) isins: HashMap<i64, Option<String>>,
    pub(super) core_accounts: Vec<book::Account>,
    pub(super) core_transactions: Vec<book::Transaction>,
    pub(super) quotes: Quotes,
    pub(super) rates: Rates,
}

/// Reads the portfolio's book and the market data the estimate needs, up to
/// `through` (the tax year's last day, or today when that is earlier).
pub(super) async fn load(
    state: &AppState,
    stored: Vec<transactions::Transaction>,
    accounts: Vec<accounts::Account>,
    through: Date,
) -> ApiResult<Loaded> {
    let summaries: BTreeMap<i64, instruments::Summary> = instruments::summaries(&state.pool)
        .await?
        .into_iter()
        .map(|summary| (summary.id, summary))
        .collect();
    let isins = instruments::isins(&state.pool).await?;
    let core_accounts = engine_accounts(&accounts);
    let core_transactions = engine_transactions(&stored);
    let held: Vec<i64> = stored
        .iter()
        .filter(|row| {
            accounts.iter().any(|account| {
                account.id == row.account_id && account.kind == AccountKind::EquitySavings
            })
        })
        .filter_map(|row| row.instrument_id)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let quotes = market::quotes_of(state, &held, through).await?;
    let rates = market::rates_of(state, &stored, &accounts, through).await?;
    Ok(Loaded {
        stored,
        accounts,
        summaries,
        isins,
        core_accounts,
        core_transactions,
        quotes,
        rates,
    })
}

/// Builds the input from the loaded data, for `year`'s income.
pub(super) fn assemble(
    loaded: &Loaded,
    year: i32,
    timezone: &jiff::tz::TimeZone,
) -> ApiResult<Input> {
    let year_of_rules = i16::try_from(year)
        .map_err(|_| ApiError::bad_request("invalid_year", "the year is out of range"))?;
    let cut = Date::new(year_of_rules, 12, 31)
        .map_err(|error| ApiError::internal(format!("the tax year is not a date: {error}")))?;
    let stored: Vec<&transactions::Transaction> =
        loaded.stored.iter().filter(|row| row.date <= cut).collect();
    let mut rows: Vec<book::Transaction> = loaded
        .core_transactions
        .iter()
        .filter(|row| row.date <= cut)
        .cloned()
        .collect();
    // The equity savings valuation reads a prefix up to each event.
    rows.sort_by_key(|row| (row.date, row.kind.rank(), row.id));
    let (_, disposals) = book::read_with_disposals(&loaded.core_accounts, &rows)
        .map_err(|error| ApiError::internal(format!("the stored book is not valid: {error}")))?;
    let base = TAX_CURRENCY;
    let by_account: BTreeMap<i64, &accounts::Account> = loaded
        .accounts
        .iter()
        .map(|account| (account.id, account))
        .collect();
    let kinds: BTreeMap<i64, InstrumentKind> = loaded
        .summaries
        .iter()
        .map(|(id, summary)| (*id, summary.kind))
        .collect();
    let convert = Convert {
        by_account: &by_account,
        kinds: &kinds,
        rates: &loaded.rates,
        base,
        year,
    };
    let (sales, skipped_sales) = converted_disposals(&disposals, &convert)?;
    let (dividends, skipped_dividends) =
        dividends::dividends_of(&stored, &loaded.summaries, &loaded.isins, &convert)?;
    let mut notices = notices::notices_of(
        loaded,
        &stored,
        year,
        skipped_sales + skipped_dividends,
        &dividends,
    );
    notices.extend(ost::limit_notices(
        &loaded.accounts,
        &stored,
        &kinds,
        cut,
        timezone,
    ));

    let valuation = Valuation {
        accounts: &loaded.core_accounts,
        transactions: &rows,
        quotes: &loaded.quotes,
        rates: &loaded.rates,
    };
    let ost = ost::events(
        &valuation,
        &loaded.accounts,
        &loaded.stored,
        cut,
        timezone,
        base,
    )?;
    Ok(Input {
        sales,
        dividends,
        ost,
        notices,
    })
}

/// A hypothetical sale, in euro, and the day's price of one unit.
pub(super) struct Hypothetical {
    /// The sale as the estimate reads it.
    pub(super) sale: book::Disposal,
    /// What one unit would fetch before the fee, in euro.
    pub(super) unit_price: Decimal,
}

/// A hypothetical sale of `quantity` units of `instrument` from `account` at
/// `price` with `fee`, for `day`, converted to the estimate's currency exactly
/// as a stored sale is. The lots come from the book's own FIFO order, and a
/// quantity larger than the account holds is refused.
///
/// The sale is refused when the estimate would leave it out: an equity savings
/// account is taxed only on a withdrawal's profit share, and the estimate covers
/// only stocks, funds, and ETFs.
pub(super) fn hypothetical(
    loaded: &Loaded,
    account: i64,
    instrument: i64,
    quantity: Decimal,
    price: Decimal,
    fee: Decimal,
    day: Date,
) -> ApiResult<Hypothetical> {
    if quantity <= Decimal::ZERO || price < Decimal::ZERO || fee < Decimal::ZERO {
        return Err(ApiError::bad_request(
            "invalid_sale",
            "the quantity must be positive and the price and fee not negative",
        ));
    }
    let account_row = loaded
        .accounts
        .iter()
        .find(|row| row.id == account)
        .ok_or_else(ApiError::not_found)?;
    if account_row.kind == AccountKind::EquitySavings {
        return Err(ApiError::conflict(
            "outside_estimate",
            "an equity savings account is taxed only on withdrawal, so a sale inside it is not a disposal",
        ));
    }
    let state = book::read_until(&loaded.core_accounts, &loaded.core_transactions, day)
        .map_err(|error| ApiError::internal(format!("the stored book is not valid: {error}")))?;
    let holding = state
        .accounts
        .get(&account)
        .and_then(|state| state.holdings.get(&instrument))
        .ok_or_else(|| ApiError::conflict("not_held", "that account holds none of it"))?;
    let kind = loaded
        .summaries
        .get(&instrument)
        .map(|summary| summary.kind);
    if !is_taxed_kind(kind) {
        return Err(ApiError::conflict(
            "outside_estimate",
            "the estimate covers stocks, funds, and ETFs; this instrument is outside it",
        ));
    }
    let rates = &loaded.rates;
    let base = TAX_CURRENCY;
    let rate = rates
        .rate(day, &account_row.currency, base)
        .ok_or_else(|| missing_rate(base, &account_row.currency, day))?;
    let unit_price = times(price, rate)?;
    let mut left = quantity;
    let mut lots = Vec::new();
    for lot in &holding.lots {
        if left <= Decimal::ZERO {
            break;
        }
        let taken = lot.quantity.min(left);
        let lot_rate = rates
            .rate(lot.acquired, &account_row.currency, base)
            .ok_or_else(|| missing_rate(base, &account_row.currency, lot.acquired))?;
        lots.push(book::DisposalLot {
            acquired: lot.acquired,
            quantity: taken,
            unit_cost: times(lot.unit_cost, lot_rate)?,
        });
        left -= taken;
    }
    if left > Decimal::ZERO {
        return Err(ApiError::conflict(
            "not_enough_units",
            "the account holds fewer units than the sale",
        ));
    }
    Ok(Hypothetical {
        sale: book::Disposal {
            // Nothing is stored, so the id is a sentinel the estimate only carries.
            transaction_id: 0,
            account_id: account,
            instrument_id: instrument,
            date: day,
            quantity,
            gross: times(quantity, unit_price)?,
            fee: times(fee, rate)?,
            lots,
        },
        unit_price,
    })
}

/// The sales in euro, each converted at its own day's rate; a sale inside an
/// equity savings account, or on an instrument outside stocks, funds, and
/// ETFs, is not part of the estimate.
fn converted_disposals(
    disposals: &[book::Disposal],
    convert: &Convert<'_>,
) -> ApiResult<(Vec<book::Disposal>, usize)> {
    let Convert {
        by_account,
        kinds,
        rates,
        base,
        year,
    } = convert;
    let mut sales = Vec::new();
    let mut skipped = 0;
    for disposal in disposals {
        let account = by_account.get(&disposal.account_id).ok_or_else(|| {
            ApiError::internal("a sale names an account the portfolio does not have")
        })?;
        if account.kind == AccountKind::EquitySavings {
            continue;
        }
        if !is_taxed_kind(kinds.get(&disposal.instrument_id).copied()) {
            if i32::from(disposal.date.year()) == *year {
                skipped += 1;
            }
            continue;
        }
        let rate = rates
            .rate(disposal.date, &account.currency, base)
            .ok_or_else(|| missing_rate(base, &account.currency, disposal.date))?;
        let mut lots = Vec::new();
        for lot in &disposal.lots {
            let lot_rate = rates
                .rate(lot.acquired, &account.currency, base)
                .ok_or_else(|| missing_rate(base, &account.currency, lot.acquired))?;
            lots.push(book::DisposalLot {
                unit_cost: lot.unit_cost * lot_rate,
                ..lot.clone()
            });
        }
        sales.push(book::Disposal {
            gross: disposal.gross * rate,
            fee: disposal.fee * rate,
            lots,
            ..disposal.clone()
        });
    }
    Ok((sales, skipped))
}

/// The product of two amounts of a hypothetical sale, refused when it leaves
/// the decimal range.
fn times(a: Decimal, b: Decimal) -> ApiResult<Decimal> {
    a.checked_mul(b)
        .ok_or_else(|| ApiError::bad_request("invalid_sale", "the sale's amounts are too large"))
}

/// Whether the estimate covers the instrument kind.
pub(super) fn is_taxed_kind(kind: Option<InstrumentKind>) -> bool {
    matches!(
        kind,
        Some(InstrumentKind::Stock | InstrumentKind::Etf | InstrumentKind::Fund)
    )
}

/// The row's rate to its account's currency, as the book reads it: one when the
/// currencies match, otherwise the stored positive rate.
pub(super) fn row_rate(
    account_currency: &str,
    row: &transactions::Transaction,
) -> ApiResult<Decimal> {
    if account_currency == row.currency {
        return Ok(Decimal::ONE);
    }
    match row.fx_rate {
        Some(rate) if rate > Decimal::ZERO => Ok(rate),
        _ => Err(ApiError::internal(
            "a transaction in another currency has no valid fx_rate",
        )),
    }
}
