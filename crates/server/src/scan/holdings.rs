//! The portfolio's holdings as a scan reads them: one row per instrument, with
//! the exposure keys its share of the money is spread over, and the match of an
//! event to the holdings its tags name.

use std::collections::BTreeMap;

use rust_decimal::Decimal;
use saffron_db::{breakdown, decimal, instruments, portfolios::Portfolio, scan};

use crate::{error::ApiResult, exposure, positions, state::AppState};

use super::reading;

/// One held instrument as a scan reads it.
pub(super) struct Held {
    pub(super) instrument_id: i64,
    pub(super) name: String,
    /// Its value in the portfolio's currency, as stored text.
    pub(super) value: String,
    /// Its share of the portfolio, as stored text.
    pub(super) percent: String,
    /// The region keys it is exposed to.
    pub(super) regions: Vec<String>,
    /// Its sector keys.
    pub(super) sectors: Vec<String>,
    /// Its currency keys.
    pub(super) currencies: Vec<String>,
}

/// The portfolio's holdings with their exposure keys, one row per instrument.
pub(super) async fn holdings(state: &AppState, portfolio: &Portfolio) -> ApiResult<Vec<Held>> {
    let positions = positions::view(state, portfolio).await?;
    let mut weights: BTreeMap<i64, (String, Decimal, Decimal)> = BTreeMap::new();
    for position in &positions.positions {
        let weight = decimal::from_text(&position.weight_percent).unwrap_or_default();
        let value = decimal::from_text(&position.value).unwrap_or_default();
        let row = weights.entry(position.instrument_id).or_insert_with(|| {
            (
                position.instrument_name.clone(),
                Decimal::ZERO,
                Decimal::ZERO,
            )
        });
        row.1 += value;
        row.2 += weight;
    }
    let summaries = instruments::summaries(&state.pool).await?;
    let by_id: BTreeMap<i64, &instruments::Summary> = summaries
        .iter()
        .map(|summary| (summary.id, summary))
        .collect();
    let mut held = Vec::with_capacity(weights.len());
    for (instrument_id, (name, value, weight)) in weights {
        let Some(summary) = by_id.get(&instrument_id) else {
            continue;
        };
        let info = crate::performance::classification(summary);
        let keys = exposure::HeldKeys::of(
            &info.region,
            summary.kind,
            &summary.currency,
            &breakdown::of(&state.pool, instrument_id).await?,
        );
        held.push(Held {
            instrument_id,
            name,
            value: decimal::to_text(value),
            percent: decimal::to_text(weight),
            regions: normalise(keys.regions),
            sectors: normalise(keys.sectors),
            currencies: normalise(keys.currencies),
        });
    }
    Ok(held)
}

/// The keys as an event's tags are written: lower case, spaces as underscores.
fn normalise(keys: Vec<String>) -> Vec<String> {
    let mut seen: Vec<String> = Vec::with_capacity(keys.len());
    for key in keys {
        let key = key.trim().to_lowercase().replace(' ', "_");
        if !seen.contains(&key) {
            seen.push(key);
        }
    }
    seen
}

/// The holdings an event matches: one whose region, sector, or currency key the
/// event names.
pub(super) fn matched_by(held: &[Held], event: &reading::Event) -> Vec<scan::Match> {
    // `unknown` is the map's sentinel for a dimension with no weights; it names
    // no exposure, so it matches nothing and matches no holding.
    let touches = |tags: &[String], keys: &[String]| {
        tags.iter()
            .filter(|tag| tag.as_str() != exposure::UNKNOWN)
            .any(|tag| {
                keys.iter()
                    .any(|key| key == tag && key != exposure::UNKNOWN)
            })
    };
    held.iter()
        .filter(|row| {
            touches(&event.regions, &row.regions)
                || touches(&event.sectors, &row.sectors)
                || touches(&event.currencies, &row.currencies)
        })
        .map(|row| scan::Match {
            instrument_id: row.instrument_id,
            name: row.name.clone(),
            percent: row.percent.clone(),
        })
        .collect()
}
