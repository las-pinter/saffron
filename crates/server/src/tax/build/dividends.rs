//! Dividend rows: their euro amount and their source, which decides the taxable
//! share and who withholds.

use std::collections::{BTreeMap, HashMap};

use saffron_core::{
    book::{self, AccountKind},
    instrument::InstrumentKind,
    tax::{self, DividendSource},
};
use saffron_db::{accounts, instruments, transactions};

use super::{
    is_taxed_kind,
    market::{Rates, missing_rate},
    row_rate,
};
use crate::error::{ApiError, ApiResult};

/// The dividends and distributions in euro, each classified by its instrument.
#[allow(clippy::too_many_arguments)]
pub(super) fn dividends_of(
    stored: &[&transactions::Transaction],
    by_account: &BTreeMap<i64, &accounts::Account>,
    summaries: &BTreeMap<i64, instruments::Summary>,
    kinds: &BTreeMap<i64, InstrumentKind>,
    isins: &HashMap<i64, Option<String>>,
    rates: &Rates,
    base: &str,
    year: i32,
) -> ApiResult<(Vec<tax::Dividend>, usize)> {
    let mut dividends = Vec::new();
    let mut skipped = 0;
    for row in stored {
        if row.kind != book::Kind::Dividend {
            continue;
        }
        let Some(amount) = row.amount else {
            continue;
        };
        let account = by_account.get(&row.account_id).ok_or_else(|| {
            ApiError::internal("a dividend names an account the portfolio does not have")
        })?;
        let kind = row.instrument_id.and_then(|id| kinds.get(&id).copied());
        if account.kind == AccountKind::EquitySavings {
            continue;
        }
        if !is_taxed_kind(kind) {
            if i32::from(row.date.year()) == year {
                skipped += 1;
            }
            continue;
        }
        let from_account = amount * row_rate(&account.currency, row)?;
        let rate = rates
            .rate(row.date, &account.currency, base)
            .ok_or_else(|| missing_rate(base, &account.currency, row.date))?;
        dividends.push(tax::Dividend {
            date: row.date,
            gross: from_account * rate,
            source: row
                .instrument_id
                .map_or(DividendSource::ForeignListed, |id| {
                    dividend_source(
                        summaries.get(&id),
                        isins.get(&id).and_then(|isin| isin.as_deref()),
                    )
                }),
        });
    }
    Ok((dividends, skipped))
}

/// Whether a dividend is Finnish, foreign, or a fund distribution.
fn dividend_source(summary: Option<&instruments::Summary>, isin: Option<&str>) -> DividendSource {
    let Some(summary) = summary else {
        return DividendSource::ForeignListed;
    };
    if matches!(summary.kind, InstrumentKind::Fund | InstrumentKind::Etf) {
        return DividendSource::Fund;
    }
    let finnish_isin = isin.is_some_and(|isin| isin.to_ascii_uppercase().starts_with("FI"));
    let helsinki = summary
        .symbol
        .as_deref()
        .is_some_and(|symbol| symbol.to_ascii_uppercase().ends_with(".HE"));
    if finnish_isin || helsinki {
        DividendSource::FinnishListed
    } else {
        DividendSource::ForeignListed
    }
}
