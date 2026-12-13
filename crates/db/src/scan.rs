//! Stored world-event scans: the day's events, the holdings each one matches,
//! and the owner's confirmations of them.

use std::collections::HashMap;

use jiff::Timestamp;
use jiff::civil::Date;
use sqlx::SqlitePool;

use crate::{reasons, time};

/// One holding a finding matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    /// The instrument.
    pub instrument_id: i64,
    /// Its name at the time of the scan.
    pub name: String,
    /// Its share of the portfolio, as stored text.
    pub percent: String,
}

/// One event the scan stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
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
    pub matched: Vec<Match>,
    /// The holdings whose reason the owner marked broken from this finding.
    pub confirmed: Vec<i64>,
}

/// One stored scan with its findings, oldest finding first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    /// Row id.
    pub id: i64,
    /// The portfolio it scanned.
    pub portfolio_id: i64,
    /// When the scan was asked for.
    pub asked_at: Timestamp,
    /// The local day it was asked on.
    pub asked_on: String,
    /// The model that answered.
    pub model: String,
    /// The model's one-paragraph summary.
    pub summary: String,
    /// Its findings.
    pub findings: Vec<Finding>,
}

/// A scan ready to store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewScan<'a> {
    /// The portfolio.
    pub portfolio_id: i64,
    /// Who asked.
    pub user_id: Option<i64>,
    /// When it was asked, as stored text.
    pub asked_at: &'a str,
    /// The local day slot.
    pub asked_on: &'a str,
    /// The answering model.
    pub model: &'a str,
    /// Its summary.
    pub summary: &'a str,
    /// The facts it was given, as stored JSON text.
    pub facts: &'a str,
    /// Its findings, in order.
    pub findings: Vec<NewFinding>,
}

/// One finding ready to store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewFinding {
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
    pub matched: Vec<Match>,
}

/// Stores `scan`; `None` when the portfolio already has one for that day.
pub async fn insert(pool: &SqlitePool, scan: &NewScan<'_>) -> Result<Option<Scan>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let id: Option<i64> = sqlx::query_scalar(
        "INSERT INTO world_scans
            (portfolio_id, user_id, asked_at, asked_on, model, summary, facts)
         VALUES (?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (portfolio_id, asked_on) DO NOTHING
         RETURNING id",
    )
    .bind(scan.portfolio_id)
    .bind(scan.user_id)
    .bind(scan.asked_at)
    .bind(scan.asked_on)
    .bind(scan.model)
    .bind(scan.summary)
    .bind(scan.facts)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(id) = id else {
        return Ok(None);
    };
    for finding in &scan.findings {
        sqlx::query(
            "INSERT INTO world_scan_findings
                (scan_id, headline, detail, regions, sectors, currencies, severity, matched)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(&finding.headline)
        .bind(&finding.detail)
        .bind(list(&finding.regions))
        .bind(list(&finding.sectors))
        .bind(list(&finding.currencies))
        .bind(&finding.severity)
        .bind(matches(&finding.matched))
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    latest(pool, scan.portfolio_id).await
}

/// The portfolio's newest scan, with its findings.
pub async fn latest(pool: &SqlitePool, portfolio: i64) -> Result<Option<Scan>, sqlx::Error> {
    let row: Option<(i64, i64, String, String, String, String)> = sqlx::query_as(
        "SELECT id, portfolio_id, asked_at, asked_on, model, summary FROM world_scans
         WHERE portfolio_id = ? ORDER BY asked_on DESC, id DESC LIMIT 1",
    )
    .bind(portfolio)
    .fetch_optional(pool)
    .await?;
    let Some((id, portfolio_id, asked_at, asked_on, model, summary)) = row else {
        return Ok(None);
    };
    let rows: Vec<FindingRow> = sqlx::query_as(
        "SELECT id, headline, detail, regions, sectors, currencies, severity, matched
         FROM world_scan_findings WHERE scan_id = ? ORDER BY id",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;
    let confirmed = confirmations(pool, id).await?;
    let mut findings = Vec::with_capacity(rows.len());
    for (id, headline, detail, regions, sectors, currencies, severity, matched) in rows {
        findings.push(Finding {
            id,
            headline,
            detail,
            regions: read_list(&regions)?,
            sectors: read_list(&sectors)?,
            currencies: read_list(&currencies)?,
            severity,
            matched: read_matches(&matched)?,
            confirmed: confirmed.get(&id).cloned().unwrap_or_default(),
        });
    }
    Ok(Some(Scan {
        id,
        portfolio_id,
        asked_at: time::from_text(&asked_at)
            .map_err(|error| corrupt("asked_at", &error.to_string()))?,
        asked_on,
        model,
        summary,
        findings,
    }))
}

/// What a confirmation did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirmed {
    /// The finding is not the portfolio's.
    NotFound,
    /// The finding does not name that holding.
    NotMatched,
    /// The holding has no written reason to break.
    NoReason,
    /// The confirmation was recorded now.
    Recorded,
    /// The confirmation stood already, and the reason is broken again in case
    /// an earlier write did not land.
    Already,
}

/// Records that `scan`'s `finding` broke `instrument`'s reason, and marks the reason
/// broken in the same transaction, so a confirmation never stands without the
/// broken reason. The owner's words are kept; only the broken day changes.
pub async fn confirm(
    pool: &SqlitePool,
    portfolio: i64,
    scan: i64,
    finding: i64,
    instrument: i64,
    today: Date,
    now: Timestamp,
) -> Result<Confirmed, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let matched: Option<String> = sqlx::query_scalar(
        "SELECT f.matched FROM world_scan_findings f
         JOIN world_scans s ON s.id = f.scan_id
         WHERE f.id = ? AND f.scan_id = ? AND s.portfolio_id = ?",
    )
    .bind(finding)
    .bind(scan)
    .bind(portfolio)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(matched) = matched else {
        return Ok(Confirmed::NotFound);
    };
    if !read_matches(&matched)?
        .iter()
        .any(|hit| hit.instrument_id == instrument)
    {
        return Ok(Confirmed::NotMatched);
    }
    let Some(reason) = reasons::of_in(&mut tx, portfolio, instrument).await? else {
        return Ok(Confirmed::NoReason);
    };
    let broken_at = reason.broken_at.or(Some(today));
    let done = sqlx::query(
        "INSERT INTO world_scan_confirmations (finding_id, instrument_id, confirmed_at)
         VALUES (?, ?, ?) ON CONFLICT DO NOTHING",
    )
    .bind(finding)
    .bind(instrument)
    .bind(time::to_text(now))
    .execute(&mut *tx)
    .await?;
    reasons::save_in(
        &mut tx,
        portfolio,
        instrument,
        &reason.reason,
        broken_at,
        now,
    )
    .await?;
    tx.commit().await?;
    Ok(if done.rows_affected() > 0 {
        Confirmed::Recorded
    } else {
        Confirmed::Already
    })
}

/// Each finding's confirmed instruments, for one scan.
async fn confirmations(
    pool: &SqlitePool,
    scan: i64,
) -> Result<HashMap<i64, Vec<i64>>, sqlx::Error> {
    let rows: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT c.finding_id, c.instrument_id FROM world_scan_confirmations c
         JOIN world_scan_findings f ON f.id = c.finding_id
         WHERE f.scan_id = ? ORDER BY c.finding_id, c.instrument_id",
    )
    .bind(scan)
    .fetch_all(pool)
    .await?;
    let mut by_finding: HashMap<i64, Vec<i64>> = HashMap::new();
    for (finding, instrument) in rows {
        by_finding.entry(finding).or_default().push(instrument);
    }
    Ok(by_finding)
}

/// A finding's row: id, headline, detail, the three tag lists, severity, and the
/// stored matches.
type FindingRow = (i64, String, String, String, String, String, String, String);

/// A string list as the JSON text the column holds.
fn list(values: &[String]) -> String {
    serde_json::to_string(values).unwrap_or_else(|_| "[]".to_owned())
}

/// The matches as the JSON text the column holds.
fn matches(values: &[Match]) -> String {
    let rows: Vec<serde_json::Value> = values
        .iter()
        .map(|hit| {
            serde_json::json!({
                "instrument_id": hit.instrument_id,
                "name": hit.name,
                "percent": hit.percent,
            })
        })
        .collect();
    serde_json::to_string(&rows).unwrap_or_else(|_| "[]".to_owned())
}

/// A stored string list.
fn read_list(text: &str) -> Result<Vec<String>, sqlx::Error> {
    serde_json::from_str(text).map_err(|error| corrupt("list", &error.to_string()))
}

/// Stored matches.
fn read_matches(text: &str) -> Result<Vec<Match>, sqlx::Error> {
    let rows: Vec<serde_json::Value> =
        serde_json::from_str(text).map_err(|error| corrupt("matched", &error.to_string()))?;
    let mut matches = Vec::with_capacity(rows.len());
    for row in rows {
        let (Some(instrument_id), Some(name), Some(percent)) = (
            row.get("instrument_id").and_then(serde_json::Value::as_i64),
            row.get("name").and_then(serde_json::Value::as_str),
            row.get("percent").and_then(serde_json::Value::as_str),
        ) else {
            return Err(corrupt("matched", &row.to_string()));
        };
        matches.push(Match {
            instrument_id,
            name: name.to_owned(),
            percent: percent.to_owned(),
        });
    }
    Ok(matches)
}

/// A stored value that does not read.
fn corrupt(column: &str, value: &str) -> sqlx::Error {
    sqlx::Error::Decode(format!("a stored scan {column} does not read: {value}").into())
}
