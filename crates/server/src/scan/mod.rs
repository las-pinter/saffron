//! The on-demand world-event scan: the model reads the news and the web for
//! events that could matter to the portfolio, Saffron tags them against the
//! exposure map, and the owner decides what to confirm.
//!
//! A scan is asked for, never scheduled. The model's text is stored as data and
//! its tags only select holdings; nothing it writes reaches the book. A
//! confirmed finding marks the owner's reason for that holding broken, which is
//! the owner's own act.

mod holdings;
mod model;
mod reading;

use holdings::{holdings, matched_by};
use model::{ask_model, prompt};

use axum::{Json, Router, extract::State, http::StatusCode, routing::post};
use saffron_db::portfolios::Role;
use saffron_db::scan::Confirmed;
use saffron_db::{audit, portfolios::Portfolio, reasons, scan, time};
use serde::{Deserialize, Serialize};

use crate::{
    auth::extract::CurrentUser,
    error::{ApiError, ApiResult},
    portfolios::guard::PortfolioAccess,
    request::{JsonBody, PathParam},
    state::AppState,
    users::record_audit,
};

/// What a scan request is logged under.
pub const PURPOSE: &str = "scan";
/// How many news items the prompt carries.
const NEWS_ITEMS: i64 = 12;

/// The routes about the scan, nested at `/portfolios/{portfolio_id}`.
pub fn routes() -> Router<AppState> {
    Router::new().route("/scan", post(ask).get(latest)).route(
        "/scans/{scan_id}/findings/{finding_id}/confirm",
        post(confirm),
    )
}

/// The path parameters of the confirm route.
#[derive(Debug, Deserialize)]
struct ConfirmParams {
    scan_id: i64,
    finding_id: i64,
}

/// A holding one finding matches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchView {
    /// The instrument.
    pub instrument_id: i64,
    /// Its name.
    pub name: String,
    /// Its share of the portfolio, in percent.
    pub percent: String,
    /// Whether the owner has confirmed this finding for it.
    pub confirmed: bool,
    /// Whether the holding has a written reason at all.
    pub has_reason: bool,
    /// Whether that reason is marked broken now, which a restore clears.
    pub broken: bool,
}

/// One event of a scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingView {
    /// Row id.
    pub id: i64,
    /// The model's headline.
    pub headline: String,
    /// The model's longer note.
    pub detail: String,
    /// The regions it names.
    pub regions: Vec<String>,
    /// The sectors it names.
    pub sectors: Vec<String>,
    /// The currencies it names.
    pub currencies: Vec<String>,
    /// How grave it is.
    pub severity: String,
    /// The holdings it matches.
    pub matched: Vec<MatchView>,
}

/// The stored scan, as the page reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanView {
    /// Its id.
    pub id: i64,
    /// The local day it was asked on.
    pub asked_on: String,
    /// When it was asked.
    pub asked_at: String,
    /// The model that answered.
    pub model: String,
    /// The model's summary.
    pub summary: String,
    /// Whether this is the installation-day scan, so today's ask is spent.
    pub scanned_today: bool,
    /// Its findings.
    pub findings: Vec<FindingView>,
}

impl ScanView {
    /// The view of `stored`, with `today` the installation's day and `written`
    /// the portfolio's reasons, so a restored reason reads as not broken.
    fn of(
        stored: scan::Scan,
        today: &str,
        written: &std::collections::HashMap<i64, reasons::Reason>,
    ) -> Self {
        let scanned_today = stored.asked_on == today;
        Self {
            id: stored.id,
            asked_on: stored.asked_on,
            asked_at: time::to_text(stored.asked_at),
            model: stored.model,
            summary: stored.summary,
            scanned_today,
            findings: stored
                .findings
                .into_iter()
                .map(|finding| FindingView {
                    id: finding.id,
                    headline: finding.headline,
                    detail: finding.detail,
                    regions: finding.regions,
                    sectors: finding.sectors,
                    currencies: finding.currencies,
                    severity: finding.severity,
                    matched: finding
                        .matched
                        .into_iter()
                        .map(|hit| MatchView {
                            confirmed: finding.confirmed.contains(&hit.instrument_id),
                            has_reason: written.contains_key(&hit.instrument_id),
                            broken: written
                                .get(&hit.instrument_id)
                                .is_some_and(|reason| reason.broken_at.is_some()),
                            instrument_id: hit.instrument_id,
                            name: hit.name,
                            percent: hit.percent,
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}

/// The view of `stored`, with the installation's day and the portfolio's
/// reasons as they stand now, so a restored reason reads as not broken.
async fn view(state: &AppState, portfolio: &Portfolio, stored: scan::Scan) -> ApiResult<ScanView> {
    let today = state
        .clock
        .now()
        .to_zoned_datetime(state.timezone.clone())
        .date()
        .to_string();
    let written = reasons::all(&state.pool, portfolio.id).await?;
    Ok(ScanView::of(stored, &today, &written))
}

/// `POST /api/portfolios/{portfolio_id}/scan`: asks the model for a scan now.
/// At most one per portfolio and local day.
async fn ask(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
) -> ApiResult<(StatusCode, Json<ScanView>)> {
    access.require(Role::Editor)?;
    let portfolio = &access.0.portfolio;
    let _run = state.world_scan_runs.lock().await;
    let now = state.clock.now();
    let today = now.to_zoned_datetime(state.timezone.clone()).date();
    let asked_on = today.to_string();
    if scan::latest(&state.pool, portfolio.id)
        .await?
        .is_some_and(|stored| stored.asked_on == asked_on)
    {
        return Err(ApiError::conflict(
            "scan_exists",
            "this portfolio has already been scanned today",
        ));
    }
    let holdings = holdings(&state, portfolio).await?;
    let (request, facts) = prompt(&state, portfolio, &holdings, session.user.id).await?;
    let (reading, model) = ask_model(&state, &request, session.user.id).await?;
    let stored = scan::insert(
        &state.pool,
        &scan::NewScan {
            portfolio_id: portfolio.id,
            user_id: Some(session.user.id),
            asked_at: &time::to_text(now),
            asked_on: &asked_on,
            model: &model,
            summary: &reading.summary,
            facts: &facts,
            findings: reading
                .events
                .iter()
                .map(|event| scan::NewFinding {
                    headline: event.headline.clone(),
                    detail: event.detail.clone(),
                    regions: event.regions.clone(),
                    sectors: event.sectors.clone(),
                    currencies: event.currencies.clone(),
                    severity: event.severity.clone(),
                    matched: matched_by(&holdings, event),
                })
                .collect(),
        },
    )
    .await?;
    let Some(stored) = stored else {
        return Err(ApiError::conflict(
            "scan_exists",
            "this portfolio has already been scanned today",
        ));
    };
    let detail = serde_json::json!({ "findings": stored.findings.len() }).to_string();
    record_audit(
        &state,
        audit::Entry {
            user_id: Some(session.user.id),
            action: "scan.create",
            target: Some(&portfolio.name),
            detail: Some(&detail),
        },
    )
    .await;
    let answer = view(&state, portfolio, stored).await?;
    Ok((StatusCode::CREATED, Json(answer)))
}

/// `GET /api/portfolios/{portfolio_id}/scan`: the portfolio's newest scan.
async fn latest(
    State(state): State<AppState>,
    access: PortfolioAccess,
) -> ApiResult<Json<ScanView>> {
    let Some(stored) = scan::latest(&state.pool, access.0.portfolio.id).await? else {
        return Err(ApiError::not_found());
    };
    Ok(Json(view(&state, &access.0.portfolio, stored).await?))
}

/// The body of a confirmation.
#[derive(Debug, Deserialize)]
struct ConfirmRequest {
    /// The holding whose reason the finding breaks.
    instrument_id: i64,
}

/// `POST /api/portfolios/{id}/scans/{scan_id}/findings/{finding_id}/confirm`:
/// the owner confirms a finding for one matched holding, which marks that
/// holding's reason broken.
async fn confirm(
    State(state): State<AppState>,
    CurrentUser(session): CurrentUser,
    access: PortfolioAccess,
    PathParam(params): PathParam<ConfirmParams>,
    JsonBody(request): JsonBody<ConfirmRequest>,
) -> ApiResult<Json<ScanView>> {
    access.require(Role::Editor)?;
    let portfolio = &access.0.portfolio;
    let Some(stored) = scan::latest(&state.pool, portfolio.id).await? else {
        return Err(ApiError::not_found());
    };
    if stored.id != params.scan_id {
        return Err(ApiError::not_found());
    }
    let now = state.clock.now();
    let today = now.to_zoned_datetime(state.timezone.clone()).date();
    // One transaction records the confirmation and breaks the reason, so a
    // retry repairs a write that failed between them.
    match scan::confirm(
        &state.pool,
        portfolio.id,
        params.scan_id,
        params.finding_id,
        request.instrument_id,
        today,
        now,
    )
    .await?
    {
        Confirmed::NotFound => return Err(ApiError::not_found()),
        Confirmed::NotMatched => {
            return Err(ApiError::conflict(
                "finding_not_matched",
                "the finding does not name that holding",
            ));
        }
        Confirmed::NoReason => {
            return Err(ApiError::conflict(
                "reason_missing",
                "write a reason for that holding first; a finding breaks a reason you wrote",
            ));
        }
        Confirmed::Recorded | Confirmed::Already => {}
    }
    record_audit(
        &state,
        audit::Entry {
            user_id: Some(session.user.id),
            action: "scan.confirm",
            target: Some(&portfolio.name),
            detail: Some(
                &serde_json::json!({
                    "finding": params.finding_id,
                    "instrument_id": request.instrument_id,
                })
                .to_string(),
            ),
        },
    )
    .await;
    let Some(stored) = scan::latest(&state.pool, portfolio.id).await? else {
        return Err(ApiError::not_found());
    };
    Ok(Json(view(&state, portfolio, stored).await?))
}

#[cfg(test)]
mod tests;
