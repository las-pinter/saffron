//! Read-only grounding tools shared by the AI features and the MCP endpoint.
//!
//! Every tool names a portfolio or an instrument the caller may read, and every
//! answer carries `as_of` (when the answer was computed) and `source` (where the
//! figures come from), so a model narrates numbers it did not invent.
//!
//! The registry is one table: each tool holds its name, description, source,
//! and inputs, and those inputs derive the JSON schema and the input check, so
//! the schema and the validation cannot drift apart. A provider adapter maps the
//! schema to its own wire key (`parameters` for OpenAI-compatible calls,
//! `inputSchema` for MCP).

use axum::http::StatusCode;
use saffron_db::{portfolios, time};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::{
    book::holdings,
    error::{ApiError, ApiResult},
    news::read,
    performance, positions, prices,
    state::AppState,
};

/// What one input of a tool holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Integer,
    Text,
}

/// One input a tool accepts.
#[derive(Debug, Clone, Copy)]
struct Input {
    name: &'static str,
    kind: Kind,
    required: bool,
    description: &'static str,
}

/// One read-only tool.
struct Tool {
    name: &'static str,
    description: &'static str,
    /// The subsystem the figures come from.
    source: &'static str,
    /// What the tool reads; the `run` dispatch matches on it, so a tool with no
    /// runner cannot be added.
    runner: Runner,
    inputs: &'static [Input],
}

/// How a tool computes its figures.
#[derive(Debug, Clone, Copy)]
enum Runner {
    Summary,
    Holdings,
    Performance,
    Lots,
    Prices,
    News,
}

/// The news tool's default page and its cap, distinct from the endpoint's.
const NEWS_LIMIT: i64 = 20;
const NEWS_LIMIT_MAX: i64 = 50;

const PORTFOLIO: Input = Input {
    name: "portfolio_id",
    kind: Kind::Integer,
    required: true,
    description: "The portfolio.",
};

const INSTRUMENT: Input = Input {
    name: "instrument_id",
    kind: Kind::Integer,
    required: true,
    description: "The instrument.",
};

const FROM: Input = Input {
    name: "from",
    kind: Kind::Text,
    required: false,
    description: "First day, YYYY-MM-DD.",
};

/// A performance call must name its range, so the answer stays bounded.
const PERFORMANCE_FROM: Input = Input {
    name: "from",
    kind: Kind::Text,
    required: true,
    description: "First day, YYYY-MM-DD.",
};

const PERFORMANCE_TO: Input = Input {
    name: "to",
    kind: Kind::Text,
    required: true,
    description: "Last day, YYYY-MM-DD.",
};

const LIMIT: Input = Input {
    name: "limit",
    kind: Kind::Integer,
    required: false,
    // Keep the number equal to `NEWS_LIMIT_MAX`, which clamps the runner.
    description: "How many items, at most 50.",
};

/// The tools, in the order the schemas list them.
const TOOLS: &[Tool] = &[
    Tool {
        name: "portfolio_summary",
        description: "The portfolio's value today, in its own currency.",
        source: "saffron-book-and-prices",
        runner: Runner::Summary,
        inputs: &[PORTFOLIO],
    },
    Tool {
        name: "holdings",
        description: "Every account's cash, realized result, holdings, and lots.",
        source: "saffron-book",
        runner: Runner::Holdings,
        inputs: &[PORTFOLIO],
    },
    Tool {
        name: "performance",
        description: "Time-weighted and money-weighted return over a date range.",
        source: "saffron-performance",
        runner: Runner::Performance,
        inputs: &[PORTFOLIO, PERFORMANCE_FROM, PERFORMANCE_TO],
    },
    Tool {
        name: "lots",
        description: "The remaining FIFO lots of one instrument.",
        source: "saffron-book",
        runner: Runner::Lots,
        inputs: &[PORTFOLIO, INSTRUMENT],
    },
    Tool {
        name: "prices",
        description: "Stored daily prices of one instrument, oldest first.",
        source: "saffron-price-store",
        runner: Runner::Prices,
        inputs: &[INSTRUMENT, FROM],
    },
    Tool {
        name: "news",
        description: "The newest news of the portfolio's held instruments.",
        source: "saffron-news",
        runner: Runner::News,
        inputs: &[PORTFOLIO, LIMIT],
    },
];

/// The tool names, in registry order.
#[must_use]
pub fn names() -> Vec<&'static str> {
    TOOLS.iter().map(|tool| tool.name).collect()
}

/// The tools with their input schemas, as an AI provider or an MCP client reads
/// them.
#[must_use]
pub fn schemas() -> Value {
    Value::Array(TOOLS.iter().map(schema_of).collect())
}

/// One tool's schema.
fn schema_of(tool: &Tool) -> Value {
    let mut properties = Map::new();
    for input in tool.inputs {
        properties.insert(
            input.name.to_owned(),
            json!({
                "type": match input.kind {
                    Kind::Integer => "integer",
                    Kind::Text => "string",
                },
                "description": input.description,
            }),
        );
    }
    let required: Vec<&str> = tool
        .inputs
        .iter()
        .filter(|input| input.required)
        .map(|input| input.name)
        .collect();
    json!({
        "name": tool.name,
        "description": tool.description,
        "input_schema": {
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        },
    })
}

/// The tools as provider definitions: name, description, and input schema.
#[must_use]
pub fn definitions() -> Vec<saffron_ai::ToolDef> {
    TOOLS
        .iter()
        .map(|tool| saffron_ai::ToolDef {
            name: tool.name.to_owned(),
            description: tool.description.to_owned(),
            // The providers take the schema itself, not the registry entry.
            input_schema: schema_of(tool)["input_schema"].clone(),
        })
        .collect()
}

/// One tool's answer: the figures, when they were computed, and where from.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Answer {
    /// When the answer was computed, as RFC 3339 UTC.
    pub as_of: String,
    /// Where the figures come from.
    pub source: String,
    /// The figures.
    pub data: Value,
}

/// Runs `name` for `user_id` with `input`; a portfolio the user may not read is
/// not found.
pub async fn call(state: &AppState, user_id: i64, name: &str, input: &Value) -> ApiResult<Answer> {
    let tool = TOOLS.iter().find(|tool| tool.name == name).ok_or_else(|| {
        ApiError::bad_request("unknown_tool", format!("there is no tool named {name:?}"))
    })?;
    validate(input, tool)?;
    let computed = time::to_text(state.clock.now());
    let data = run(state, user_id, tool, input).await?;
    Ok(Answer {
        as_of: computed,
        source: tool.source.to_owned(),
        data,
    })
}

/// The figures `tool` answers with.
async fn run(state: &AppState, user_id: i64, tool: &Tool, input: &Value) -> ApiResult<Value> {
    match tool.runner {
        Runner::Summary => {
            let portfolio = readable_portfolio(state, user_id, input).await?;
            let view = positions::view(state, &portfolio).await?;
            Ok(json!({
                "base_currency": view.base_currency,
                "valuation_day": view.as_of,
                "total": view.total,
                "unpriced_instruments": view.unpriced_instruments,
                "unpriced_currencies": view.unpriced_currencies,
            }))
        }
        Runner::Holdings => {
            let portfolio = readable_portfolio(state, user_id, input).await?;
            to_value(holdings::load(state, portfolio.id).await?)
        }
        Runner::Performance => {
            let portfolio = readable_portfolio(state, user_id, input).await?;
            let view = performance::report_view(
                state,
                &portfolio,
                optional_text(input, "from"),
                optional_text(input, "to"),
            )
            .await?;
            to_value(view)
        }
        Runner::Lots => {
            let portfolio = readable_portfolio(state, user_id, input).await?;
            let instrument_id = integer(input, "instrument_id")?;
            let accounts = holdings::load(state, portfolio.id).await?;
            let mut rows = Vec::new();
            for account in accounts {
                for holding in account.holdings {
                    if holding.instrument_id == instrument_id {
                        rows.push(json!({
                            "account_id": account.account_id,
                            "currency": account.currency,
                            "quantity": holding.quantity,
                            "cost_basis": holding.cost_basis,
                            "average_cost": holding.average_cost,
                            "lots": holding.lots,
                        }));
                    }
                }
            }
            Ok(json!({ "instrument_id": instrument_id, "accounts": rows }))
        }
        Runner::Prices => {
            let instrument_id = integer(input, "instrument_id")?;
            let points =
                prices::history_for(state, instrument_id, optional_text(input, "from")).await?;
            Ok(json!({ "instrument_id": instrument_id, "points": points }))
        }
        Runner::News => {
            let portfolio = readable_portfolio(state, user_id, input).await?;
            let limit = optional_integer(input, "limit")
                .unwrap_or(NEWS_LIMIT)
                .clamp(1, NEWS_LIMIT_MAX);
            let items = read::for_portfolio(state, portfolio.id, limit, None).await?;
            Ok(json!({ "items": items }))
        }
    }
}

/// The portfolio of the call, if the caller may read it.
async fn readable_portfolio(
    state: &AppState,
    user_id: i64,
    input: &Value,
) -> ApiResult<portfolios::Portfolio> {
    let portfolio_id = integer(input, "portfolio_id")?;
    portfolios::access(&state.pool, user_id, portfolio_id)
        .await?
        .map(|access| access.portfolio)
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found", "no such portfolio"))
}

/// A value as JSON, or an internal error when it cannot be.
fn to_value<T: Serialize>(value: T) -> ApiResult<Value> {
    serde_json::to_value(value)
        .map_err(|error| ApiError::internal(format!("the tool answer cannot be shown: {error}")))
}

/// Refuses an input that does not match the tool's schema.
fn validate(input: &Value, tool: &Tool) -> ApiResult<()> {
    let Value::Object(map) = input else {
        return Err(invalid("the tool input is an object"));
    };
    for key in map.keys() {
        if !tool.inputs.iter().any(|input| input.name == key) {
            return Err(invalid(&format!("{key} is not an input of {}", tool.name)));
        }
    }
    for field in tool.inputs {
        match map.get(field.name) {
            None if field.required => return Err(invalid(&format!("{} is required", field.name))),
            None => {}
            Some(value) => {
                let fits = match field.kind {
                    Kind::Integer => value.as_i64().is_some(),
                    Kind::Text => value.as_str().is_some(),
                };
                if !fits {
                    return Err(invalid(&format!("{} has the wrong type", field.name)));
                }
            }
        }
    }
    Ok(())
}

/// The bad-input refusal, with `why`.
fn invalid(why: &str) -> ApiError {
    ApiError::bad_request(
        "invalid_tool_input",
        format!("the tool input is invalid: {why}"),
    )
}

/// One required integer of a validated input.
fn integer(input: &Value, name: &str) -> ApiResult<i64> {
    input.get(name).and_then(Value::as_i64).ok_or_else(|| {
        ApiError::bad_request(
            "invalid_tool_input",
            format!("the tool needs an integer {name}"),
        )
    })
}

/// An optional text of a validated input.
fn optional_text<'a>(input: &'a Value, name: &str) -> Option<&'a str> {
    input.get(name).and_then(Value::as_str)
}

/// An optional integer of a validated input.
fn optional_integer(input: &Value, name: &str) -> Option<i64> {
    input.get(name).and_then(Value::as_i64)
}
