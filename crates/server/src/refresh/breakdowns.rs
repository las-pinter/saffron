//! The scheduled breakdown fetch: once a day, each fund or ETF with an ISIN is
//! asked to FT for its region, sector, and holding weights. A dimension the
//! user entered by hand is never touched, and a failed fetch leaves the stored
//! weights as they were.

use jiff::{SignedDuration, Timestamp};
use saffron_core::instrument::Isin;
use saffron_db::breakdown::{self, Source, Weight};
use saffron_market::{MarketError, ft};

use crate::{settings::ft_fallback, state::AppState};

/// How many funds one tick asks FT for.
pub const BREAKDOWN_BATCH: usize = 10;
/// How long a fund waits after one attempt before another, whatever its result.
pub const BREAKDOWN_RETRY: SignedDuration = SignedDuration::from_hours(24);

/// Fetches the breakdown of every due fund, up to [`BREAKDOWN_BATCH`], and
/// returns how many weights were stored. A failure is logged and the fund waits
/// a day; the stored weights stay as they were.
pub async fn fetch_due(state: &AppState, now: Timestamp) -> usize {
    // FT's terms are unreviewed, so the provider switch gates its every use,
    // the breakdown fetch included.
    match ft_fallback(state).await {
        Ok(true) => {}
        Ok(false) => return 0,
        Err(error) => {
            tracing::warn!(%error, "cannot read the FT provider switch");
            return 0;
        }
    }
    let Some(before) = now.checked_sub(BREAKDOWN_RETRY).ok() else {
        return 0;
    };
    let candidates = match breakdown::due(&state.pool, before).await {
        Ok(candidates) => candidates,
        Err(error) => {
            tracing::warn!(%error, "cannot list the funds to break down");
            return 0;
        }
    };
    let mut asked = 0;
    let mut stored = 0;
    for (instrument, isin) in candidates {
        if asked >= BREAKDOWN_BATCH {
            break;
        }
        let Some(isin) = Isin::parse(&isin) else {
            continue;
        };
        asked += 1;
        match state.market.ft.breakdown(&isin).await {
            Ok(found) => {
                let weights = weights_of(found);
                match breakdown::store_fetched(&state.pool, instrument, &weights).await {
                    Ok(count) => stored += count,
                    Err(error) => tracing::warn!(%error, instrument, "cannot store the breakdown"),
                }
            }
            Err(MarketError::NotFound) => {}
            Err(error) => tracing::warn!(%error, %isin, "the breakdown fetch failed"),
        }
        if let Err(error) = breakdown::record_attempt(&state.pool, instrument, now).await {
            tracing::warn!(%error, instrument, "cannot record the breakdown attempt");
        }
    }
    stored
}

/// The weights FT's answer carries, tagged with FT as their source.
fn weights_of(found: ft::FtBreakdown) -> Vec<Weight> {
    let as_of = found.as_of.map(|day| day.to_string());
    let mut weights = Vec::new();
    let lists = [
        (breakdown::Dimension::Region, found.regions),
        (breakdown::Dimension::Sector, found.sectors),
        (breakdown::Dimension::Holding, found.holdings),
    ];
    for (dimension, rows) in lists {
        for (key, weight) in rows {
            weights.push(Weight {
                dimension,
                key,
                weight,
                source: Source::Ft,
                as_of: as_of.clone(),
            });
        }
    }
    weights
}
