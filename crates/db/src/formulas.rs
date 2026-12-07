//! Portfolio formulas: stored expressions shown as metrics and watched as alert
//! conditions.
//!
//! A formula belongs to one portfolio. Its optional alert rule is written with it
//! in one transaction, so a stored formula and its rule agree.

use sqlx::{SqliteConnection, SqlitePool};

use crate::alerts;

/// A formula as it is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Formula {
    /// Row id.
    pub id: i64,
    /// The portfolio it belongs to.
    pub portfolio_id: i64,
    /// Its name, unique in the portfolio.
    pub name: String,
    /// What it reads: `portfolio` or `holding`.
    pub scope: String,
    /// The stored expression.
    pub expression: String,
    /// A short note for the reader.
    pub description: String,
    /// How a metric shows it: `number`, `percent`, or `currency`.
    pub format: String,
    /// Whether the overview or holding page shows it.
    pub show_as_metric: bool,
    /// Who created it, when they still exist.
    pub created_by: Option<i64>,
    /// When it was created, as stored text.
    pub created_at: String,
    /// When it last changed, as stored text.
    pub updated_at: String,
}

/// The alert rule a formula is created with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlertSettings {
    /// Whether the alert also goes to the phone.
    pub push: bool,
}

/// A changed alert setting for an existing formula.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlertUpdate {
    /// Whether the daily pass considers it.
    pub enabled: bool,
    /// Whether its alerts also go to the phone.
    pub push: bool,
}

/// The fields of a new formula.
#[derive(Debug, Clone, Copy)]
pub struct NewFormula<'a> {
    /// The portfolio it belongs to.
    pub portfolio_id: i64,
    /// Who creates it.
    pub created_by: Option<i64>,
    /// Its name.
    pub name: &'a str,
    /// Its scope.
    pub scope: &'a str,
    /// Its expression.
    pub expression: &'a str,
    /// Its description.
    pub description: &'a str,
    /// Its metric format.
    pub format: &'a str,
    /// Whether it shows as a metric.
    pub show_as_metric: bool,
    /// Its alert rule, when it is created with one.
    pub alert: Option<AlertSettings>,
}

/// The fields a formula change may set.
#[derive(Debug, Clone, Copy)]
pub struct FormulaUpdate<'a> {
    /// The name.
    pub name: &'a str,
    /// The scope.
    pub scope: &'a str,
    /// The expression.
    pub expression: &'a str,
    /// The description.
    pub description: &'a str,
    /// The metric format.
    pub format: &'a str,
    /// Whether it shows as a metric.
    pub show_as_metric: bool,
}

type FormulaRow = (
    i64,
    i64,
    String,
    String,
    String,
    String,
    String,
    i64,
    Option<i64>,
    String,
    String,
);

fn formula_of(row: FormulaRow) -> Formula {
    let (
        id,
        portfolio_id,
        name,
        scope,
        expression,
        description,
        format,
        show_as_metric,
        created_by,
        created_at,
        updated_at,
    ) = row;
    Formula {
        id,
        portfolio_id,
        name,
        scope,
        expression,
        description,
        format,
        show_as_metric: show_as_metric != 0,
        created_by,
        created_at,
        updated_at,
    }
}

/// The formulas of `portfolio_id`, by id.
pub async fn list(pool: &SqlitePool, portfolio_id: i64) -> Result<Vec<Formula>, sqlx::Error> {
    let rows: Vec<FormulaRow> = sqlx::query_as(
        "SELECT id, portfolio_id, name, scope, expression, description, format, show_as_metric,
                created_by, created_at, updated_at
         FROM formulas WHERE portfolio_id = ? ORDER BY id",
    )
    .bind(portfolio_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(formula_of).collect())
}

/// One formula of `portfolio_id`.
pub async fn get(
    pool: &SqlitePool,
    portfolio_id: i64,
    id: i64,
) -> Result<Option<Formula>, sqlx::Error> {
    let mut connection = pool.acquire().await?;
    get_on(&mut connection, portfolio_id, id).await
}

async fn get_on(
    connection: &mut SqliteConnection,
    portfolio_id: i64,
    id: i64,
) -> Result<Option<Formula>, sqlx::Error> {
    let row: Option<FormulaRow> = sqlx::query_as(
        "SELECT id, portfolio_id, name, scope, expression, description, format, show_as_metric,
                created_by, created_at, updated_at
         FROM formulas WHERE portfolio_id = ? AND id = ?",
    )
    .bind(portfolio_id)
    .bind(id)
    .fetch_optional(connection)
    .await?;
    Ok(row.map(formula_of))
}

/// How many formulas `portfolio_id` holds.
pub async fn count(pool: &SqlitePool, portfolio_id: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM formulas WHERE portfolio_id = ?")
        .bind(portfolio_id)
        .fetch_one(pool)
        .await
}

/// Stores `new` and its alert rule, when it has one.
pub async fn create(
    pool: &SqlitePool,
    new: &NewFormula<'_>,
    at: &str,
) -> Result<Formula, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO formulas
            (portfolio_id, name, scope, expression, description, format, show_as_metric,
             created_by, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(new.portfolio_id)
    .bind(new.name)
    .bind(new.scope)
    .bind(new.expression)
    .bind(new.description)
    .bind(new.format)
    .bind(i64::from(new.show_as_metric))
    .bind(new.created_by)
    .bind(at)
    .bind(at)
    .fetch_one(&mut *tx)
    .await?;
    if let Some(alert) = new.alert {
        alerts::create_formula_rule_on(&mut tx, new.portfolio_id, id, alert.push, at).await?;
    }
    tx.commit().await?;
    Ok(Formula {
        id,
        portfolio_id: new.portfolio_id,
        name: new.name.to_owned(),
        scope: new.scope.to_owned(),
        expression: new.expression.to_owned(),
        description: new.description.to_owned(),
        format: new.format.to_owned(),
        show_as_metric: new.show_as_metric,
        created_by: new.created_by,
        created_at: at.to_owned(),
        updated_at: at.to_owned(),
    })
}

/// Changes a formula and, when asked, its alert rule; `None` when it does not exist.
pub async fn update(
    pool: &SqlitePool,
    portfolio_id: i64,
    id: i64,
    change: &FormulaUpdate<'_>,
    alert: Option<AlertUpdate>,
    at: &str,
) -> Result<Option<Formula>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let changed = sqlx::query(
        "UPDATE formulas
         SET name = ?, scope = ?, expression = ?, description = ?, format = ?,
             show_as_metric = ?, updated_at = ?
         WHERE portfolio_id = ? AND id = ?",
    )
    .bind(change.name)
    .bind(change.scope)
    .bind(change.expression)
    .bind(change.description)
    .bind(change.format)
    .bind(i64::from(change.show_as_metric))
    .bind(at)
    .bind(portfolio_id)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if changed.rows_affected() == 0 {
        return Ok(None);
    }
    if let Some(update) = alert {
        match alerts::formula_rule_on(&mut tx, portfolio_id, id).await? {
            Some(rule) => {
                alerts::set_rule_enabled_on(
                    &mut tx,
                    portfolio_id,
                    rule.id,
                    update.enabled,
                    update.push,
                    at,
                )
                .await?;
            }
            // A disabled formula still gets no rule: the editor creates it on first
            // enable, and a rule that never existed has no history to keep.
            None if update.enabled => {
                alerts::create_formula_rule_on(&mut tx, portfolio_id, id, update.push, at).await?;
            }
            None => {}
        }
    }
    let stored = get_on(&mut tx, portfolio_id, id).await?;
    tx.commit().await?;
    Ok(stored)
}

/// Deletes a formula, its alert rule, and its alerts; false when it does not exist.
pub async fn delete(pool: &SqlitePool, portfolio_id: i64, id: i64) -> Result<bool, sqlx::Error> {
    let deleted = sqlx::query("DELETE FROM formulas WHERE portfolio_id = ? AND id = ?")
        .bind(portfolio_id)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(deleted.rows_affected() > 0)
}
