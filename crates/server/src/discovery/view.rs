//! The discover view: the portfolio's allocation, and the universe plus its
//! watchlist ranked by the fit score.

use std::collections::{BTreeMap, BTreeSet};

use rust_decimal::Decimal;
use saffron_core::instrument::InstrumentKind;
use saffron_db::{decimal, discovery, portfolios::Portfolio};
use serde::{Deserialize, Serialize};

use crate::{
    error::ApiResult,
    performance::{self, ShareView},
    state::AppState,
};

use super::metrics::{self, FitInput};

/// How many candidates the AI review reads.
pub const REVIEW_TOP: usize = 10;

/// The discover page of one portfolio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoverView {
    /// The local day of the newest scan, when any candidate has one.
    pub scanned_day: Option<String>,
    /// The asset-class allocation at the portfolio's last close.
    pub allocation: Vec<ShareView>,
    /// The universe and the watchlist, best fit first.
    pub candidates: Vec<CandidateView>,
    /// The day the notes below belong to.
    pub reviewed_day: Option<String>,
}

/// One candidate as the discover page shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateView {
    /// The instrument.
    pub instrument_id: i64,
    /// Its name.
    pub name: String,
    /// Its kind, as stored.
    pub kind: String,
    /// Its ISIN, when known.
    pub isin: Option<String>,
    /// The currency its prices are quoted in.
    pub currency: String,
    /// Its primary listing's symbol.
    pub symbol: Option<String>,
    /// Its asset class, stored or derived.
    pub asset_class: String,
    /// Its region, stored or derived.
    pub region: String,
    /// The total expense ratio in percent, when known.
    pub fee_percent: Option<String>,
    /// The six-month return in percent, when the scan has a price history.
    pub return_6m: Option<String>,
    /// The worst drawdown inside the window, in percent.
    pub drawdown: Option<String>,
    /// The day the figures come from.
    pub as_of: Option<String>,
    /// When the scan ran, as RFC 3339 UTC.
    pub checked_at: Option<String>,
    /// The fit score in percent, when the scan has metrics.
    pub fit_percent: Option<String>,
    /// Whether this portfolio watches it.
    pub watched: bool,
    /// The AI's note, when today's review wrote one.
    pub note: Option<String>,
}

/// Builds the discover view of `portfolio`.
pub(crate) async fn discover(state: &AppState, portfolio: &Portfolio) -> ApiResult<DiscoverView> {
    let mut rows: BTreeMap<i64, discovery::UniverseRow> = discovery::universe(&state.pool)
        .await?
        .into_iter()
        .map(|row| (row.instrument_id, row))
        .collect();
    let watched: BTreeSet<i64> = discovery::watchlist(&state.pool, portfolio.id)
        .await?
        .into_iter()
        .collect();
    let missing: Vec<i64> = watched
        .iter()
        .copied()
        .filter(|id| !rows.contains_key(id))
        .collect();
    if !missing.is_empty() {
        for row in discovery::rows(&state.pool, &missing).await? {
            rows.insert(row.instrument_id, row);
        }
    }
    let report = performance::report_view(state, portfolio, None, None).await?;
    let targets: BTreeMap<&str, (Decimal, Decimal)> = report
        .allocation
        .asset_class
        .iter()
        .filter_map(|share| {
            let target = share.target_percent.as_deref().and_then(parse)?;
            let weight = parse(&share.weight_percent)?;
            Some((share.key.as_str(), (weight, target)))
        })
        .collect();
    let returns: Vec<(i64, Decimal)> = rows
        .values()
        .filter_map(|row| {
            let scan = row.scan.as_ref()?;
            Some((row.instrument_id, parse(&scan.return_6m)?))
        })
        .collect();
    let ranks: BTreeMap<i64, Decimal> = metrics::percentiles(&returns).into_iter().collect();
    let (reviewed_day, notes) = notes_of(state, portfolio.id).await?;
    let mut scored: Vec<(Decimal, CandidateView)> = Vec::new();
    let mut unscored: Vec<CandidateView> = Vec::new();
    let mut scanned_day: Option<String> = None;
    for row in rows.into_values() {
        let candidate = candidate(&row, watched.contains(&row.instrument_id));
        let Some(scan) = &row.scan else {
            unscored.push(candidate);
            continue;
        };
        // A scan day is a local date, so the newest is the lexicographic maximum.
        scanned_day = scanned_day.max(Some(scan.day.clone()));
        let Some(fit) = fit_of(&row, &targets, &ranks) else {
            unscored.push(candidate);
            continue;
        };
        scored.push((fit, candidate));
    }
    scored.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| left.1.name.cmp(&right.1.name))
    });
    unscored.sort_by(|left, right| left.name.cmp(&right.name));
    let mut candidates: Vec<CandidateView> = scored
        .into_iter()
        .map(|(fit, mut candidate)| {
            candidate.fit_percent = Some(decimal::to_text(fit));
            candidate
        })
        .chain(unscored)
        .map(|mut candidate| {
            candidate.note = notes.get(&candidate.instrument_id).cloned();
            candidate
        })
        .collect();
    candidates.shrink_to_fit();
    Ok(DiscoverView {
        scanned_day,
        allocation: report.allocation.asset_class,
        candidates,
        reviewed_day,
    })
}

/// A row's asset class and region: the stored value, or the one its kind and
/// listing imply.
pub(super) fn classification(row: &discovery::UniverseRow) -> (String, String) {
    let kind = InstrumentKind::parse(&row.kind).unwrap_or(InstrumentKind::Other);
    (
        row.asset_class
            .clone()
            .unwrap_or_else(|| performance::default_asset_class(kind).to_owned()),
        row.region
            .clone()
            .unwrap_or_else(|| performance::default_region(row.symbol.as_deref()).to_owned()),
    )
}

/// One row as a candidate.
fn candidate(row: &discovery::UniverseRow, watched: bool) -> CandidateView {
    let (asset_class, region) = classification(row);
    CandidateView {
        instrument_id: row.instrument_id,
        name: row.name.clone(),
        kind: row.kind.clone(),
        isin: row.isin.clone(),
        currency: row.currency.clone(),
        symbol: row.symbol.clone(),
        asset_class,
        region,
        fee_percent: row.fee_percent.clone(),
        return_6m: row.scan.as_ref().map(|scan| scan.return_6m.clone()),
        drawdown: row.scan.as_ref().map(|scan| scan.drawdown.clone()),
        as_of: row.scan.as_ref().map(|scan| scan.as_of.clone()),
        checked_at: row.scan.as_ref().map(|scan| scan.checked_at.clone()),
        fit_percent: None,
        watched,
        note: None,
    }
}

/// The fit of one row, when it has metrics and a fee or drawdown to weigh.
fn fit_of(
    row: &discovery::UniverseRow,
    targets: &BTreeMap<&str, (Decimal, Decimal)>,
    ranks: &BTreeMap<i64, Decimal>,
) -> Option<Decimal> {
    let scan = row.scan.as_ref()?;
    let (class, _) = classification(row);
    let drift_points = targets
        .get(class.as_str())
        .map(|(weight, target)| (*target - *weight).max(Decimal::ZERO));
    Some(metrics::fit(&FitInput {
        return_score: ranks.get(&row.instrument_id).copied()?,
        fee_percent: row.fee_percent.as_deref().and_then(parse),
        drawdown: parse(&scan.drawdown)?,
        drift_points,
    }))
}

/// The newest day with notes, and the notes keyed by instrument.
async fn notes_of(
    state: &AppState,
    portfolio_id: i64,
) -> ApiResult<(Option<String>, BTreeMap<i64, String>)> {
    let Some(day) = discovery::last_note_day(&state.pool, portfolio_id).await? else {
        return Ok((None, BTreeMap::new()));
    };
    let notes = discovery::notes(&state.pool, portfolio_id, &day)
        .await?
        .into_iter()
        .collect();
    Ok((Some(day), notes))
}

/// The candidates the AI review reads: the best-fitting ones with metrics.
pub(crate) fn review_candidates(view: &DiscoverView) -> Vec<&CandidateView> {
    view.candidates
        .iter()
        .filter(|candidate| candidate.fit_percent.is_some())
        .take(REVIEW_TOP)
        .collect()
}

/// A decimal stored as text.
fn parse(text: &str) -> Option<Decimal> {
    decimal::from_text(text).ok()
}
