//! The position block of a reading's prompt, built from the portfolio's report.

use std::collections::BTreeMap;

use saffron_ai::prompt::HoldingLine;
use saffron_db::{decimal, instruments, portfolios::Portfolio};

use crate::{error::ApiResult, news::is_held, state::AppState};

/// One `HoldingLine` per instrument the portfolio holds, added across accounts;
/// an instrument the report could not price is held without a value.
pub(super) async fn positions_of(
    state: &AppState,
    portfolio: &Portfolio,
) -> ApiResult<BTreeMap<i64, HoldingLine>> {
    let view = crate::positions::view(state, portfolio).await?;
    let mut lines: BTreeMap<i64, HoldingLine> = BTreeMap::new();
    for position in view.positions {
        let value = decimal::from_text(&position.value).ok();
        let weight = decimal::from_text(&position.weight_percent).ok();
        match lines.entry(position.instrument_id) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(HoldingLine {
                    name: position.instrument_name,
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
    for account in crate::book::holdings::load(state, portfolio.id).await? {
        for holding in account.holdings {
            if lines.contains_key(&holding.instrument_id) || !is_held(&holding.quantity) {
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
