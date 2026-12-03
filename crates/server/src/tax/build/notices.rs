//! What the estimate could not include, or read as an assumption.

use saffron_core::{book, tax};
use saffron_db::{accounts, transactions};

use super::{Loaded, RULES_YEAR};

/// The notice for contributed cash past the equity savings account's limit.
pub(in crate::tax) fn contribution_notice() -> String {
    "The app does not enforce the equity savings account's 100,000 euro contributed-cash \
     limit; one of them has contributed more than that."
        .to_owned()
}

/// The notices for `year`'s estimate.
pub(super) fn notices_of(
    loaded: &Loaded,
    stored: &[&transactions::Transaction],
    year: i32,
    skipped: usize,
    dividends: &[tax::Dividend],
) -> Vec<String> {
    let mut notices = vec![
        "The figures cover this portfolio only: the 1,000 euro small-disposal \
         tests and the loss pool apply to the whole taxpayer."
            .to_owned(),
    ];
    if year != RULES_YEAR {
        notices.push(format!(
            "The {RULES_YEAR} tax rules and rates are applied to {year}'s income."
        ));
    }
    let year_rows: Vec<_> = stored
        .iter()
        .filter(|row| i32::from(row.date.year()) == year)
        .collect();
    let is_ost = |account_id: i64| {
        loaded.accounts.iter().any(|account: &accounts::Account| {
            account.id == account_id
                && account.kind == saffron_core::book::AccountKind::EquitySavings
        })
    };
    if year_rows
        .iter()
        .any(|row| row.kind == book::Kind::Interest && !is_ost(row.account_id))
    {
        notices
            .push("Interest rows are capital income but are not part of this estimate.".to_owned());
    }
    if year_rows
        .iter()
        .any(|row| row.kind == book::Kind::Fee && !is_ost(row.account_id))
    {
        notices.push(
            "Standalone fee rows are not part of this estimate; a fee recorded with its trade is."
                .to_owned(),
        );
    }
    if skipped > 0 {
        notices.push(format!(
            "{skipped} row(s) on bonds, crypto, or other instruments are outside this \
             estimate; the 1,000 euro tests count only the rows in it."
        ));
    }
    if dividends.iter().any(|dividend| {
        i32::from(dividend.date.year()) == year
            && dividend.source == tax::DividendSource::ForeignListed
    }) {
        notices.push(
            "A foreign dividend is read as the qualifying treaty case (85% taxable) because \
             the book records no source country, and its source withholding is not in the \
             book, so no credit is shown."
                .to_owned(),
        );
    }
    if stored.iter().any(|row| {
        matches!(row.kind, book::Kind::TransferIn | book::Kind::TransferOut)
            && is_ost(row.account_id)
    }) {
        notices.push(
            "Stored transfer units in an equity savings account are valued but were not \
             counted as cash deposits; the profit share may be off."
                .to_owned(),
        );
    }
    notices
}
