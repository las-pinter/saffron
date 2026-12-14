//! Alert rules and the alerts they fired.

use sqlx::{SqliteConnection, SqlitePool};

/// A rule as it is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    /// Row id.
    pub id: i64,
    /// The portfolio it watches.
    pub portfolio_id: i64,
    /// What it watches for.
    pub kind: String,
    /// The security, for the rules that name one.
    pub instrument_id: Option<i64>,
    /// The formula a `formula` rule watches.
    pub formula_id: Option<i64>,
    /// The value the rule compares against; `None` for a stale-price or formula rule.
    pub threshold: Option<String>,
    /// Whether the daily pass considers it.
    pub enabled: bool,
    /// How far its alerts travel: `info`, `watch`, or `act`.
    pub grade: String,
    /// The grade of its weaker readings, for the kinds that grade two ways.
    pub lower_grade: Option<String>,
    /// When it was created, as stored text.
    pub created_at: String,
    /// When it last changed, as stored text.
    pub updated_at: String,
}

/// An alert that fired.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    /// Row id.
    pub id: i64,
    /// The rule that fired.
    pub rule_id: i64,
    /// The rule's kind, joined from the rule.
    pub kind: String,
    /// The portfolio it belongs to.
    pub portfolio_id: i64,
    /// The security it names, when it names one.
    pub instrument_id: Option<i64>,
    /// A class key, a price date, or another qualifier.
    pub detail: Option<String>,
    /// The security's display name, when it names one.
    pub instrument_name: Option<String>,
    /// The security's price currency, when it names one.
    pub instrument_currency: Option<String>,
    /// The measured value.
    pub value: String,
    /// The rule's threshold at the time; `None` for a stale-price alert.
    pub threshold: Option<String>,
    /// When it fired, as stored text.
    pub fired_at: String,
    /// When it was read, if it has been.
    pub read_at: Option<String>,
    /// The grade it was raised with.
    pub grade: String,
}

/// The fields of an alert about to be stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAlert {
    /// The rule that fired.
    pub rule_id: i64,
    /// Its portfolio.
    pub portfolio_id: i64,
    /// The security, when the rule names one.
    pub instrument_id: Option<i64>,
    /// A class key, a price date, or another qualifier.
    pub detail: Option<String>,
    /// The measured value.
    pub value: String,
    /// The rule's threshold at the time; `None` for a stale-price alert.
    pub threshold: Option<String>,
    /// The grade it is raised with.
    pub grade: String,
}

type RuleRow = (
    i64,
    i64,
    String,
    Option<i64>,
    Option<i64>,
    Option<String>,
    i64,
    String,
    Option<String>,
    String,
    String,
);

/// An alert row with its rule's kind: id, rule, kind, portfolio, instrument, detail,
/// value, threshold, fired at, read at, instrument name, instrument currency, grade.
type AlertRow = (
    i64,
    i64,
    String,
    i64,
    Option<i64>,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    Option<String>,
    String,
    Option<String>,
    String,
);

fn alert_of(row: AlertRow) -> Alert {
    let (
        id,
        rule_id,
        kind,
        portfolio_id,
        instrument_id,
        detail,
        instrument_name,
        instrument_currency,
        value,
        threshold,
        fired_at,
        read_at,
        grade,
    ) = row;
    Alert {
        id,
        rule_id,
        kind,
        portfolio_id,
        instrument_id,
        detail,
        instrument_name,
        instrument_currency,
        value,
        threshold,
        fired_at,
        read_at,
        grade,
    }
}

fn rule_of(row: RuleRow) -> Rule {
    let (
        id,
        portfolio_id,
        kind,
        instrument_id,
        formula_id,
        threshold,
        enabled,
        grade,
        lower_grade,
        created_at,
        updated_at,
    ) = row;
    Rule {
        id,
        portfolio_id,
        kind,
        instrument_id,
        formula_id,
        threshold,
        enabled: enabled != 0,
        grade,
        lower_grade,
        created_at,
        updated_at,
    }
}

/// The typed rules of `portfolio_id`, enabled or not, by id. A formula's rule is
/// managed with its formula, not in this list.
pub async fn rules(pool: &SqlitePool, portfolio_id: i64) -> Result<Vec<Rule>, sqlx::Error> {
    let rows: Vec<RuleRow> = sqlx::query_as(
        "SELECT id, portfolio_id, kind, instrument_id, formula_id, threshold, enabled, grade,
                lower_grade, created_at, updated_at
         FROM alert_rules WHERE portfolio_id = ? AND kind <> 'formula' ORDER BY id",
    )
    .bind(portfolio_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(rule_of).collect())
}

/// The rules the daily pass considers, by id.
pub async fn enabled_rules(pool: &SqlitePool, portfolio_id: i64) -> Result<Vec<Rule>, sqlx::Error> {
    let rows: Vec<RuleRow> = sqlx::query_as(
        "SELECT id, portfolio_id, kind, instrument_id, formula_id, threshold, enabled, grade,
                lower_grade, created_at, updated_at
         FROM alert_rules WHERE portfolio_id = ? AND enabled = 1 ORDER BY id",
    )
    .bind(portfolio_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(rule_of).collect())
}

/// One rule of `portfolio_id`.
pub async fn rule(
    pool: &SqlitePool,
    portfolio_id: i64,
    id: i64,
) -> Result<Option<Rule>, sqlx::Error> {
    let row: Option<RuleRow> = sqlx::query_as(
        "SELECT id, portfolio_id, kind, instrument_id, formula_id, threshold, enabled, grade,
                lower_grade, created_at, updated_at
         FROM alert_rules WHERE portfolio_id = ? AND id = ?",
    )
    .bind(portfolio_id)
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(rule_of))
}

/// Whether `portfolio` already watches `kind`.
pub async fn has_kind(
    pool: &SqlitePool,
    portfolio_id: i64,
    kind: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM alert_rules WHERE portfolio_id = ? AND kind = ?)",
    )
    .bind(portfolio_id)
    .bind(kind)
    .fetch_one(pool)
    .await
}

/// Stores a new rule and returns it.
pub async fn create_rule(
    pool: &SqlitePool,
    portfolio_id: i64,
    kind: &str,
    instrument_id: Option<i64>,
    threshold: Option<&str>,
    grades: Grades<'_>,
    at: &str,
) -> Result<Rule, sqlx::Error> {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO alert_rules
            (portfolio_id, kind, instrument_id, threshold, enabled, grade, lower_grade,
             created_at, updated_at)
         VALUES (?, ?, ?, ?, 1, ?, ?, ?, ?) RETURNING id",
    )
    .bind(portfolio_id)
    .bind(kind)
    .bind(instrument_id)
    .bind(threshold)
    .bind(grades.grade)
    .bind(grades.lower)
    .bind(at)
    .bind(at)
    .fetch_one(pool)
    .await?;
    Ok(Rule {
        id,
        portfolio_id,
        kind: kind.to_owned(),
        instrument_id,
        formula_id: None,
        threshold: threshold.map(str::to_owned),
        enabled: true,
        grade: grades.grade.to_owned(),
        lower_grade: grades.lower.map(str::to_owned),
        created_at: at.to_owned(),
        updated_at: at.to_owned(),
    })
}

/// A rule's grade, and the grade of its weaker readings when its kind has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grades<'a> {
    /// The grade of the rule's alerts.
    pub grade: &'a str,
    /// The grade of its weaker readings.
    pub lower: Option<&'a str>,
}

/// Changes a rule's threshold, enabled state, and grades; false when it does not
/// exist.
pub async fn update_rule(
    pool: &SqlitePool,
    portfolio_id: i64,
    id: i64,
    threshold: Option<&str>,
    enabled: bool,
    grades: Grades<'_>,
    at: &str,
) -> Result<bool, sqlx::Error> {
    let changed = sqlx::query(
        "UPDATE alert_rules SET threshold = ?, enabled = ?, grade = ?, lower_grade = ?,
                updated_at = ?
         WHERE portfolio_id = ? AND id = ?",
    )
    .bind(threshold)
    .bind(i64::from(enabled))
    .bind(grades.grade)
    .bind(grades.lower)
    .bind(at)
    .bind(portfolio_id)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(changed.rows_affected() > 0)
}

/// A formula's alert rule, when it has one.
pub async fn formula_rule(
    pool: &SqlitePool,
    portfolio_id: i64,
    formula_id: i64,
) -> Result<Option<Rule>, sqlx::Error> {
    let mut connection = pool.acquire().await?;
    formula_rule_on(&mut connection, portfolio_id, formula_id).await
}

/// [`formula_rule`] on a caller's connection, so a write lands with it.
pub(crate) async fn formula_rule_on(
    connection: &mut SqliteConnection,
    portfolio_id: i64,
    formula_id: i64,
) -> Result<Option<Rule>, sqlx::Error> {
    let row: Option<RuleRow> = sqlx::query_as(
        "SELECT id, portfolio_id, kind, instrument_id, formula_id, threshold, enabled, grade,
                lower_grade, created_at, updated_at
         FROM alert_rules WHERE portfolio_id = ? AND formula_id = ? AND kind = 'formula'",
    )
    .bind(portfolio_id)
    .bind(formula_id)
    .fetch_optional(connection)
    .await?;
    Ok(row.map(rule_of))
}

/// Every formula rule of `portfolio_id`, by rule id.
pub async fn formula_rules(pool: &SqlitePool, portfolio_id: i64) -> Result<Vec<Rule>, sqlx::Error> {
    let rows: Vec<RuleRow> = sqlx::query_as(
        "SELECT id, portfolio_id, kind, instrument_id, formula_id, threshold, enabled, grade,
                lower_grade, created_at, updated_at
         FROM alert_rules WHERE portfolio_id = ? AND kind = 'formula' ORDER BY id",
    )
    .bind(portfolio_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(rule_of).collect())
}

/// Stores a formula's alert rule on a caller's transaction.
pub(crate) async fn create_formula_rule_on(
    connection: &mut SqliteConnection,
    portfolio_id: i64,
    formula_id: i64,
    grade: &str,
    at: &str,
) -> Result<Rule, sqlx::Error> {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO alert_rules
            (portfolio_id, kind, formula_id, threshold, enabled, grade, created_at, updated_at)
         VALUES (?, 'formula', ?, NULL, 1, ?, ?, ?) RETURNING id",
    )
    .bind(portfolio_id)
    .bind(formula_id)
    .bind(grade)
    .bind(at)
    .bind(at)
    .fetch_one(connection)
    .await?;
    Ok(Rule {
        id,
        portfolio_id,
        kind: "formula".to_owned(),
        instrument_id: None,
        formula_id: Some(formula_id),
        threshold: None,
        enabled: true,
        grade: grade.to_owned(),
        lower_grade: None,
        created_at: at.to_owned(),
        updated_at: at.to_owned(),
    })
}

/// Sets a formula rule's enabled flag and grade on a caller's transaction; false
/// when the portfolio has no such formula rule.
pub(crate) async fn set_rule_enabled_on(
    connection: &mut SqliteConnection,
    portfolio_id: i64,
    id: i64,
    enabled: bool,
    grade: &str,
    at: &str,
) -> Result<bool, sqlx::Error> {
    let changed = sqlx::query(
        "UPDATE alert_rules SET enabled = ?, grade = ?, updated_at = ?
         WHERE portfolio_id = ? AND id = ? AND kind = 'formula'",
    )
    .bind(i64::from(enabled))
    .bind(grade)
    .bind(at)
    .bind(portfolio_id)
    .bind(id)
    .execute(connection)
    .await?;
    Ok(changed.rows_affected() > 0)
}

/// Deletes a rule and its alerts; false when it does not exist.
pub async fn delete_rule(
    pool: &SqlitePool,
    portfolio_id: i64,
    id: i64,
) -> Result<bool, sqlx::Error> {
    let deleted = sqlx::query("DELETE FROM alert_rules WHERE portfolio_id = ? AND id = ?")
        .bind(portfolio_id)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(deleted.rows_affected() > 0)
}

/// The portfolios with at least one enabled rule, archived ones left out: an
/// archived portfolio is read-only, and its inbox goes quiet with it.
pub async fn portfolios_with_rules(pool: &SqlitePool) -> Result<Vec<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT DISTINCT r.portfolio_id
         FROM alert_rules r JOIN portfolios p ON p.id = r.portfolio_id
         WHERE r.enabled = 1 AND p.archived_at IS NULL
         ORDER BY r.portfolio_id",
    )
    .fetch_all(pool)
    .await
}

/// The portfolios with at least one enabled rule of `kind`, archived ones left
/// out.
pub async fn portfolios_with_kind(pool: &SqlitePool, kind: &str) -> Result<Vec<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT DISTINCT r.portfolio_id
         FROM alert_rules r JOIN portfolios p ON p.id = r.portfolio_id
         WHERE r.enabled = 1 AND p.archived_at IS NULL AND r.kind = ?
         ORDER BY r.portfolio_id",
    )
    .bind(kind)
    .fetch_all(pool)
    .await
}

/// Stores `alert` unless the same rule, target, and detail fired since `since`.
///
/// Returns the new row's id, or `None` while the cooldown still holds.
pub async fn record(
    pool: &SqlitePool,
    alert: &NewAlert,
    fired_at: &str,
    since: &str,
) -> Result<Option<i64>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let id = record_on(&mut tx, alert, fired_at, since).await?;
    tx.commit().await?;
    Ok(id)
}

/// [`record`] on a caller's transaction, so another write lands with it.
pub(crate) async fn record_on(
    tx: &mut sqlx::SqliteConnection,
    alert: &NewAlert,
    fired_at: &str,
    since: &str,
) -> Result<Option<i64>, sqlx::Error> {
    let cooling: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM alerts
         WHERE rule_id = ? AND instrument_id IS ? AND detail IS ? AND fired_at > ?
         LIMIT 1",
    )
    .bind(alert.rule_id)
    .bind(alert.instrument_id)
    .bind(alert.detail.as_deref())
    .bind(since)
    .fetch_optional(&mut *tx)
    .await?;
    if cooling.is_some() {
        return Ok(None);
    }
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO alerts
            (rule_id, portfolio_id, instrument_id, detail, value, threshold, fired_at, grade)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(alert.rule_id)
    .bind(alert.portfolio_id)
    .bind(alert.instrument_id)
    .bind(alert.detail.as_deref())
    .bind(&alert.value)
    .bind(&alert.threshold)
    .bind(fired_at)
    .bind(&alert.grade)
    .fetch_one(&mut *tx)
    .await?;
    Ok(Some(id))
}

/// The newest alerts of `portfolio_id`; `unread_only` skips the read ones.
pub async fn recent(
    pool: &SqlitePool,
    portfolio_id: i64,
    limit: i64,
    unread_only: bool,
) -> Result<Vec<Alert>, sqlx::Error> {
    let rows: Vec<AlertRow> = sqlx::query_as(
        "SELECT a.id, a.rule_id, r.kind, a.portfolio_id, a.instrument_id, a.detail,
                i.name, i.currency, a.value, a.threshold, a.fired_at, a.read_at, a.grade
         FROM alerts a
         JOIN alert_rules r ON r.id = a.rule_id
         LEFT JOIN instruments i ON i.id = a.instrument_id
         WHERE a.portfolio_id = ? AND (? = 0 OR a.read_at IS NULL)
         ORDER BY a.fired_at DESC, a.id DESC LIMIT ?",
    )
    .bind(portfolio_id)
    .bind(i64::from(unread_only))
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(alert_of).collect())
}

/// The alerts of `portfolio_id` graded `watch` or `act` that fired at or after
/// `since`, newest first: the ones a digest carries.
pub async fn graded_since(
    pool: &SqlitePool,
    portfolio_id: i64,
    since: &str,
    limit: i64,
) -> Result<Vec<Alert>, sqlx::Error> {
    let rows: Vec<AlertRow> = sqlx::query_as(
        "SELECT a.id, a.rule_id, r.kind, a.portfolio_id, a.instrument_id, a.detail,
                i.name, i.currency, a.value, a.threshold, a.fired_at, a.read_at, a.grade
         FROM alerts a
         JOIN alert_rules r ON r.id = a.rule_id
         LEFT JOIN instruments i ON i.id = a.instrument_id
         WHERE a.portfolio_id = ? AND a.grade IN ('watch', 'act') AND a.fired_at >= ?
         ORDER BY a.fired_at DESC, a.id DESC LIMIT ?",
    )
    .bind(portfolio_id)
    .bind(since)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(alert_of).collect())
}

/// How many alerts of `portfolio_id` fired at or after `since`, by rule kind
/// and grade, in kind then grade order.
pub async fn counts_since(
    pool: &SqlitePool,
    portfolio_id: i64,
    since: &str,
) -> Result<Vec<(String, String, i64)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT r.kind, a.grade, count(*) FROM alerts a
         JOIN alert_rules r ON r.id = a.rule_id
         WHERE a.portfolio_id = ? AND a.fired_at >= ?
         GROUP BY r.kind, a.grade ORDER BY r.kind, a.grade",
    )
    .bind(portfolio_id)
    .bind(since)
    .fetch_all(pool)
    .await
}

/// Claims push slots for `ids` and returns the ids that got one, lowest first.
///
/// At most `cap` alerts carry a `pushed_at` in `[from, until)`; a claimed alert
/// is stamped `at`. One statement counts and stamps, so two passes at once
/// cannot both take the last slot. An alert already pushed is not claimed again.
pub async fn claim_pushes(
    pool: &SqlitePool,
    ids: &[i64],
    window: (&str, &str),
    cap: i64,
    at: &str,
) -> Result<Vec<i64>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let (from, until) = window;
    let list = serde_json::to_string(ids).map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    let mut claimed: Vec<i64> = sqlx::query_scalar(
        "UPDATE alerts SET pushed_at = ?
         WHERE id IN (
             SELECT id FROM alerts
             WHERE id IN (SELECT value FROM json_each(?)) AND pushed_at IS NULL
             ORDER BY id
             LIMIT max(0, ? - (SELECT count(*) FROM alerts
                               WHERE pushed_at >= ? AND pushed_at < ?))
         )
         RETURNING id",
    )
    .bind(at)
    .bind(list)
    .bind(cap)
    .bind(from)
    .bind(until)
    .fetch_all(pool)
    .await?;
    claimed.sort_unstable();
    Ok(claimed)
}

/// The level each risk figure was last seen at by a risk-level rule.
pub async fn risk_levels(
    pool: &SqlitePool,
    rule_id: i64,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    sqlx::query_as("SELECT figure, level FROM alert_risk_levels WHERE rule_id = ? ORDER BY figure")
        .bind(rule_id)
        .fetch_all(pool)
        .await
}

/// Stores the levels a risk-level rule saw, replacing what it saw before.
pub async fn store_risk_levels(
    pool: &SqlitePool,
    rule_id: i64,
    levels: &[(&str, &str)],
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    for (figure, level) in levels {
        sqlx::query(
            "INSERT INTO alert_risk_levels (rule_id, figure, level) VALUES (?, ?, ?)
             ON CONFLICT (rule_id, figure) DO UPDATE SET level = excluded.level",
        )
        .bind(rule_id)
        .bind(figure)
        .bind(level)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

/// Marks one alert read; false when the portfolio has no such alert.
pub async fn mark_read(
    pool: &SqlitePool,
    portfolio_id: i64,
    id: i64,
    at: &str,
) -> Result<bool, sqlx::Error> {
    let changed = sqlx::query("UPDATE alerts SET read_at = ? WHERE portfolio_id = ? AND id = ?")
        .bind(at)
        .bind(portfolio_id)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(changed.rows_affected() > 0)
}

/// Marks every unread alert of `portfolio_id` read; returns how many changed.
pub async fn mark_all_read(
    pool: &SqlitePool,
    portfolio_id: i64,
    at: &str,
) -> Result<u64, sqlx::Error> {
    let changed =
        sqlx::query("UPDATE alerts SET read_at = ? WHERE portfolio_id = ? AND read_at IS NULL")
            .bind(at)
            .bind(portfolio_id)
            .execute(pool)
            .await?;
    Ok(changed.rows_affected())
}

/// How many alerts of `portfolio_id` are unread.
pub async fn unread_count(pool: &SqlitePool, portfolio_id: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM alerts WHERE portfolio_id = ? AND read_at IS NULL")
        .bind(portfolio_id)
        .fetch_one(pool)
        .await
}
