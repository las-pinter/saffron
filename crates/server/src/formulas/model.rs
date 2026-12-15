//! The formula API's types: the requests it accepts, the views it answers, and
//! the checks a definition passes before it is stored.

use saffron_core::formula::{EvalError, Scope, Value, fields, function_signatures};
use saffron_db::{alerts::Rule, decimal, formulas::Formula as Stored};
use serde::{Deserialize, Serialize};

use crate::{
    alerts::Grade,
    error::{ApiError, ApiResult},
};

/// What a formula reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormulaScope {
    /// Portfolio-wide values.
    Portfolio,
    /// One holding at a time.
    Holding,
}

impl FormulaScope {
    /// The stored name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Portfolio => "portfolio",
            Self::Holding => "holding",
        }
    }

    /// The scope named `text`, if there is one.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "portfolio" => Some(Self::Portfolio),
            "holding" => Some(Self::Holding),
            _ => None,
        }
    }

    /// The engine scope this names.
    #[must_use]
    pub const fn engine(self) -> Scope {
        match self {
            Self::Portfolio => Scope::Portfolio,
            Self::Holding => Scope::Holding,
        }
    }
}

/// How a metric is formatted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormulaFormat {
    /// Two decimals.
    #[default]
    Number,
    /// Two decimals and a percent sign.
    Percent,
    /// The portfolio's base currency.
    Currency,
}

impl FormulaFormat {
    /// The stored name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Number => "number",
            Self::Percent => "percent",
            Self::Currency => "currency",
        }
    }

    /// The format named `text`, if there is one.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "number" => Some(Self::Number),
            "percent" => Some(Self::Percent),
            "currency" => Some(Self::Currency),
            _ => None,
        }
    }
}

/// A formula as the API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FormulaView {
    /// Row id.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// What it reads.
    pub scope: FormulaScope,
    /// The stored expression.
    pub expression: String,
    /// Its description.
    pub description: String,
    /// How a metric shows it.
    pub format: FormulaFormat,
    /// Whether the overview or holding page shows it.
    pub show_as_metric: bool,
    /// Its alert rule, when it has one.
    pub alert: Option<FormulaAlertView>,
    /// The values it reads now: one for a portfolio formula, and one per holding
    /// of the named instrument for a holding formula.
    pub values: Vec<FormulaValueView>,
    /// When it was created.
    pub created_at: String,
    /// When it last changed.
    pub updated_at: String,
}

impl FormulaView {
    /// Builds a view from the stored row, its rule, and the values read for it.
    pub fn new(
        stored: Stored,
        rule: Option<&Rule>,
        values: Vec<FormulaValueView>,
    ) -> ApiResult<Self> {
        let scope = FormulaScope::parse(&stored.scope).ok_or_else(|| {
            ApiError::internal(format!("stored formula scope `{}`", stored.scope))
        })?;
        let format = FormulaFormat::parse(&stored.format).ok_or_else(|| {
            ApiError::internal(format!("stored formula format `{}`", stored.format))
        })?;
        Ok(Self {
            id: stored.id,
            name: stored.name,
            scope,
            expression: stored.expression,
            description: stored.description,
            format,
            show_as_metric: stored.show_as_metric,
            alert: rule.map(FormulaAlertView::try_from).transpose()?,
            values,
            created_at: stored.created_at,
            updated_at: stored.updated_at,
        })
    }
}

/// A formula's alert rule as the API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FormulaAlertView {
    /// The rule row.
    pub rule_id: i64,
    /// Whether the daily pass considers it.
    pub enabled: bool,
    /// How far its alerts travel.
    pub grade: Grade,
}

impl TryFrom<&Rule> for FormulaAlertView {
    type Error = ApiError;

    fn try_from(rule: &Rule) -> ApiResult<Self> {
        Ok(Self {
            rule_id: rule.id,
            enabled: rule.enabled,
            grade: Grade::stored(&rule.grade)?,
        })
    }
}

/// What kind of value a formula produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueKind {
    /// A decimal number.
    Number,
    /// A boolean.
    Boolean,
    /// A text.
    Text,
}

/// One formula value, or why it has none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FormulaValueView {
    /// The account the holding value belongs to; absent for a portfolio value.
    pub account_id: Option<i64>,
    /// The kind of value, when it evaluated.
    pub kind: Option<ValueKind>,
    /// The value as text, when it evaluated.
    pub text: Option<String>,
    /// Why it has no value, when it does not.
    pub unavailable: Option<String>,
}

impl FormulaValueView {
    /// A value that evaluated.
    #[must_use]
    pub fn of_value(account_id: Option<i64>, value: &Value) -> Self {
        let (kind, text) = match value {
            Value::Number(number) => (ValueKind::Number, decimal::to_text(*number)),
            Value::Boolean(flag) => (ValueKind::Boolean, flag.to_string()),
            Value::Text(text) => (ValueKind::Text, text.clone()),
        };
        Self {
            account_id,
            kind: Some(kind),
            text: Some(text),
            unavailable: None,
        }
    }

    /// An evaluation result, or the reason it has none.
    #[must_use]
    pub fn of_result(account_id: Option<i64>, result: Result<Value, EvalError>) -> Self {
        match result {
            Ok(value) => Self::of_value(account_id, &value),
            Err(error) => Self::unavailable(account_id, &error.to_string()),
        }
    }

    /// A value that could not be read, with its reason.
    #[must_use]
    pub fn unavailable(account_id: Option<i64>, reason: &str) -> Self {
        Self {
            account_id,
            kind: None,
            text: None,
            unavailable: Some(reason.to_owned()),
        }
    }
}

/// The values a preview read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PreviewView {
    /// One value for a portfolio expression, and one per matching holding for a
    /// holding expression.
    pub values: Vec<FormulaValueView>,
}

/// The field and function reference a formula author reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FormulaSchemaView {
    /// The portfolio scope's names.
    pub portfolio: ScopeSchemaView,
    /// The holding scope's names.
    pub holding: ScopeSchemaView,
}

/// One scope's field and function names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScopeSchemaView {
    /// The field names.
    pub fields: Vec<&'static str>,
    /// The function signatures, each with its arguments.
    pub functions: Vec<&'static str>,
}

/// The reference for both scopes, read from the engine's own tables.
#[must_use]
pub fn schema() -> FormulaSchemaView {
    FormulaSchemaView {
        portfolio: ScopeSchemaView {
            fields: fields(Scope::Portfolio),
            functions: function_signatures(Scope::Portfolio),
        },
        holding: ScopeSchemaView {
            fields: fields(Scope::Holding),
            functions: function_signatures(Scope::Holding),
        },
    }
}

/// Body of `POST /api/portfolios/{portfolio_id}/formulas`.
#[derive(Debug, Deserialize)]
pub struct CreateRequest {
    /// Its name.
    pub name: String,
    /// What it reads.
    pub scope: FormulaScope,
    /// Its expression.
    pub expression: String,
    /// Its description.
    #[serde(default)]
    pub description: String,
    /// How a metric shows it.
    #[serde(default)]
    pub format: FormulaFormat,
    /// Whether the overview or holding page shows it.
    #[serde(default = "metric_on")]
    pub show_as_metric: bool,
    /// Its alert rule, when it should have one.
    #[serde(default)]
    pub alert: Option<AlertRequest>,
}

/// An alert setting in a formula request.
#[derive(Debug, Deserialize)]
pub struct AlertRequest {
    /// Whether the daily pass considers it.
    #[serde(default = "alert_on")]
    pub enabled: bool,
    /// How far its alerts travel; `info` when absent. The editor asks `act` for
    /// a rule made from a sell template.
    #[serde(default)]
    pub grade: Option<Grade>,
}

/// Body of `PATCH /api/portfolios/{portfolio_id}/formulas/{formula_id}`.
#[derive(Debug, Deserialize)]
pub struct UpdateRequest {
    /// Its name.
    #[serde(default)]
    pub name: Option<String>,
    /// What it reads.
    #[serde(default)]
    pub scope: Option<FormulaScope>,
    /// Its expression.
    #[serde(default)]
    pub expression: Option<String>,
    /// Its description.
    #[serde(default)]
    pub description: Option<String>,
    /// How a metric shows it.
    #[serde(default)]
    pub format: Option<FormulaFormat>,
    /// Whether the overview or holding page shows it.
    #[serde(default)]
    pub show_as_metric: Option<bool>,
    /// Its alert setting, when it changes.
    #[serde(default)]
    pub alert: Option<UpdateAlertRequest>,
}

/// An alert setting in a formula update; an absent `enabled` keeps the stored
/// value.
#[derive(Debug, Deserialize)]
pub struct UpdateAlertRequest {
    /// Whether the daily pass considers it.
    #[serde(default)]
    pub enabled: Option<bool>,
    /// How far its alerts travel; the stored grade when absent.
    #[serde(default)]
    pub grade: Option<Grade>,
}

/// Body of `POST /api/portfolios/{portfolio_id}/formulas/preview`.
#[derive(Debug, Deserialize)]
pub struct PreviewRequest {
    /// What it reads.
    pub scope: FormulaScope,
    /// The expression to check and read.
    pub expression: String,
    /// The instrument a holding expression reads.
    #[serde(default)]
    pub instrument_id: Option<i64>,
}

/// Query parameters of `GET /api/portfolios/{portfolio_id}/formulas`.
#[derive(Debug, Deserialize)]
pub struct ListQuery {
    /// The instrument whose holding values are read.
    #[serde(default)]
    pub instrument_id: Option<i64>,
}

/// A new metric shows until its owner says otherwise.
fn metric_on() -> bool {
    true
}

/// A new alert is on until its owner says otherwise.
fn alert_on() -> bool {
    true
}
