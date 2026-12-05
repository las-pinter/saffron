//! Grounding tools shared by the AI features and the MCP endpoint.
//!
//! The read tools name a portfolio or an instrument the caller may read, and
//! every answer carries `as_of` (when the answer was computed) and `source`
//! (where the figures come from), so a model narrates numbers it did not
//! invent. The write tools change the book and are offered only to an MCP token
//! with the write scope; the AI features see the read tools alone.
//!
//! The registry is one table: each tool holds its name, description, source,
//! scope, and inputs, and those inputs derive the JSON schema and the input
//! check, so the schema and the validation cannot drift apart. A provider
//! adapter maps the schema to its own wire key (`parameters` for
//! OpenAI-compatible calls, `inputSchema` for MCP).

mod read;
mod write;

use saffron_db::time;
use serde::Serialize;
use serde_json::{Map, Value, json};

use axum::http::StatusCode;

use crate::{
    error::{ApiError, ApiResult},
    state::AppState,
};

/// What a token may call: the read tools, or those and the ones that write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Read,
    Write,
    /// The tools the AI features see: the read tools, and the ones that are
    /// kept off the MCP surface.
    Ai,
}

impl Scope {
    /// The scope `text` names, when it names one.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "read" => Some(Self::Read),
            "write" => Some(Self::Write),
            _ => None,
        }
    }

    /// The scope as it is stored and shown.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Ai => "ai",
        }
    }
}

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

/// One tool.
struct Tool {
    name: &'static str,
    description: &'static str,
    /// The subsystem the figures come from.
    source: &'static str,
    /// The narrowest token scope that may call it.
    scope: Scope,
    /// Whether only the AI features see it, never an MCP token.
    ai_only: bool,
    /// What the tool does; the `run` dispatch matches on it, so a tool with no
    /// runner cannot be added.
    runner: Runner,
    inputs: &'static [Input],
}

/// How a tool does its work.
#[derive(Debug, Clone, Copy)]
enum Runner {
    Read(ReadRunner),
    Search,
    AddTransaction,
    EditTransaction,
    EnterPrice,
}

/// What a read tool computes.
#[derive(Debug, Clone, Copy)]
pub(super) enum ReadRunner {
    Summary,
    Holdings,
    Performance,
    Lots,
    Prices,
    News,
}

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

const QUERY: Input = Input {
    name: "query",
    kind: Kind::Text,
    required: true,
    description: "What to search the public web for, at most 400 characters.",
};

const ACCOUNT: Input = Input {
    name: "account_id",
    kind: Kind::Integer,
    required: true,
    description: "The portfolio's account the row belongs to.",
};

const TRANSACTION: Input = Input {
    name: "transaction_id",
    kind: Kind::Integer,
    required: true,
    description: "The stored transaction to replace.",
};

const KIND: Input = Input {
    name: "kind",
    kind: Kind::Text,
    required: true,
    description: "buy, sell, dividend, fee, deposit, withdrawal, interest, split, transfer_in, or transfer_out.",
};

const DATE: Input = Input {
    name: "date",
    kind: Kind::Text,
    required: true,
    description: "The day, YYYY-MM-DD.",
};

const QUANTITY: Input = Input {
    name: "quantity",
    kind: Kind::Text,
    required: false,
    description: "Units, for the kinds that move a security.",
};

const PRICE: Input = Input {
    name: "price",
    kind: Kind::Text,
    required: false,
    description: "Price per unit in the transaction's currency.",
};

const AMOUNT: Input = Input {
    name: "amount",
    kind: Kind::Text,
    required: false,
    description: "Cash amount, for the kinds that move cash.",
};

const FEE: Input = Input {
    name: "fee",
    kind: Kind::Text,
    required: false,
    description: "Fee paid with the row.",
};

const CURRENCY: Input = Input {
    name: "currency",
    kind: Kind::Text,
    required: false,
    description: "The row's currency; the account's by default.",
};

const FX_RATE: Input = Input {
    name: "fx_rate",
    kind: Kind::Text,
    required: false,
    description: "Account-currency units per unit of the row's currency, when they differ.",
};

const NOTE: Input = Input {
    name: "note",
    kind: Kind::Text,
    required: false,
    description: "A short note.",
};

const CLOSE: Input = Input {
    name: "close",
    kind: Kind::Text,
    required: true,
    description: "The close or NAV of the day, in the instrument's currency.",
};

/// The security a row names, for the kinds that move one.
const SECURITY: Input = Input {
    name: "instrument_id",
    kind: Kind::Integer,
    required: false,
    description: "The security, for the kinds that name one.",
};

/// The tools, in the order the schemas list them.
const TOOLS: &[Tool] = &[
    Tool {
        name: "portfolio_summary",
        description: "The portfolio's value today, in its own currency.",
        source: "saffron-book-and-prices",
        scope: Scope::Read,
        ai_only: false,
        runner: Runner::Read(ReadRunner::Summary),
        inputs: &[PORTFOLIO],
    },
    Tool {
        name: "holdings",
        description: "Every account's cash, realized result, holdings, and lots.",
        source: "saffron-book",
        scope: Scope::Read,
        ai_only: false,
        runner: Runner::Read(ReadRunner::Holdings),
        inputs: &[PORTFOLIO],
    },
    Tool {
        name: "performance",
        description: "Time-weighted and money-weighted return over a date range.",
        source: "saffron-performance",
        scope: Scope::Read,
        ai_only: false,
        runner: Runner::Read(ReadRunner::Performance),
        inputs: &[PORTFOLIO, PERFORMANCE_FROM, PERFORMANCE_TO],
    },
    Tool {
        name: "lots",
        description: "The remaining FIFO lots of one instrument.",
        source: "saffron-book",
        scope: Scope::Read,
        ai_only: false,
        runner: Runner::Read(ReadRunner::Lots),
        inputs: &[PORTFOLIO, INSTRUMENT],
    },
    Tool {
        name: "prices",
        description: "Stored daily prices of one instrument, oldest first.",
        source: "saffron-price-store",
        scope: Scope::Read,
        ai_only: false,
        runner: Runner::Read(ReadRunner::Prices),
        inputs: &[INSTRUMENT, FROM],
    },
    Tool {
        name: "news",
        description: "The newest news of the portfolio's held instruments.",
        source: "saffron-news",
        scope: Scope::Read,
        ai_only: false,
        runner: Runner::Read(ReadRunner::News),
        inputs: &[PORTFOLIO, LIMIT],
    },
    Tool {
        name: "web_search",
        description: "Searches the public web for current information and returns page titles, URLs, and short excerpts.",
        source: "exa",
        scope: Scope::Read,
        ai_only: true,
        runner: Runner::Search,
        inputs: &[QUERY],
    },
    Tool {
        name: "add_transaction",
        description: "Adds one transaction to an account of the portfolio.",
        source: "saffron-book",
        scope: Scope::Write,
        ai_only: false,
        runner: Runner::AddTransaction,
        inputs: &[
            PORTFOLIO, ACCOUNT, KIND, DATE, SECURITY, QUANTITY, PRICE, AMOUNT, FEE, CURRENCY,
            FX_RATE, NOTE,
        ],
    },
    Tool {
        name: "edit_transaction",
        description: "Replaces every field of one stored transaction, as the editor does.",
        source: "saffron-book",
        scope: Scope::Write,
        ai_only: false,
        runner: Runner::EditTransaction,
        inputs: &[
            PORTFOLIO,
            TRANSACTION,
            ACCOUNT,
            KIND,
            DATE,
            SECURITY,
            QUANTITY,
            PRICE,
            AMOUNT,
            FEE,
            CURRENCY,
            FX_RATE,
            NOTE,
        ],
    },
    Tool {
        name: "enter_price",
        description: "Enters the price of one day by hand, in the instrument's currency.",
        source: "saffron-price-store",
        scope: Scope::Write,
        ai_only: false,
        runner: Runner::EnterPrice,
        inputs: &[INSTRUMENT, DATE, CLOSE],
    },
];

/// The read tools' names, which the AI features may call.
#[must_use]
pub fn names() -> Vec<&'static str> {
    names_for(Scope::Read)
}

/// The names a token of `scope` may call, in registry order.
#[must_use]
pub fn names_for(scope: Scope) -> Vec<&'static str> {
    visible(scope).map(|tool| tool.name).collect()
}

/// The tools a token of `scope` may call.
fn visible(scope: Scope) -> impl Iterator<Item = &'static Tool> {
    TOOLS.iter().filter(move |tool| match scope {
        Scope::Read => tool.scope == Scope::Read && !tool.ai_only,
        Scope::Write => !tool.ai_only,
        Scope::Ai => tool.scope == Scope::Read,
    })
}

/// The read tools with their input schemas, as an AI provider reads them.
#[must_use]
pub fn schemas() -> Value {
    Value::Array(visible(Scope::Read).map(schema_of).collect())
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

/// The AI tools as provider definitions, without the web search.
#[must_use]
pub fn definitions() -> Vec<saffron_ai::ToolDef> {
    definitions_with(false)
}

/// The AI tools as provider definitions; `search` adds the web search.
#[must_use]
pub fn definitions_with(search: bool) -> Vec<saffron_ai::ToolDef> {
    visible(Scope::Ai)
        .filter(|tool| search || !tool.ai_only)
        .map(|tool| saffron_ai::ToolDef {
            name: tool.name.to_owned(),
            description: tool.description.to_owned(),
            // The providers take the schema itself, not the registry entry.
            input_schema: schema_of(tool)["input_schema"].clone(),
        })
        .collect()
}

/// The tools a token of `scope` may call, as provider definitions.
#[must_use]
pub fn definitions_for(scope: Scope) -> Vec<saffron_ai::ToolDef> {
    visible(scope)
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
/// not found, and a write tool is unknown to a read-only token.
pub async fn call(
    state: &AppState,
    user_id: i64,
    name: &str,
    input: &Value,
    scope: Scope,
) -> ApiResult<Answer> {
    call_as(state, Some(user_id), name, input, scope).await
}

/// [`call`] for an unattended AI job, which has no user to scope a read by.
pub async fn call_as(
    state: &AppState,
    user_id: Option<i64>,
    name: &str,
    input: &Value,
    scope: Scope,
) -> ApiResult<Answer> {
    let tool = visible(scope)
        .find(|tool| tool.name == name)
        .ok_or_else(|| {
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
async fn run(
    state: &AppState,
    user_id: Option<i64>,
    tool: &Tool,
    input: &Value,
) -> ApiResult<Value> {
    match tool.runner {
        Runner::Read(runner) => read::run(state, user_id.unwrap_or_default(), runner, input).await,
        Runner::Search => web_search(state, user_id, input).await,
        Runner::AddTransaction => {
            write::add_transaction(state, user_id.unwrap_or_default(), input).await
        }
        Runner::EditTransaction => {
            write::edit_transaction(state, user_id.unwrap_or_default(), input).await
        }
        Runner::EnterPrice => write::enter_price(state, user_id.unwrap_or_default(), input).await,
    }
}

/// A value as JSON, or an internal error when it cannot be.
pub(super) fn to_value<T: Serialize>(value: T) -> ApiResult<Value> {
    serde_json::to_value(value)
        .map_err(|error| ApiError::internal(format!("the tool answer cannot be shown: {error}")))
}

/// Runs one web search through Exa.
async fn web_search(state: &AppState, user_id: Option<i64>, input: &Value) -> ApiResult<Value> {
    let Some(key) = crate::search::settings::key(state).await? else {
        return Err(ApiError::bad_request(
            "search_not_configured",
            "the Exa search key is not set",
        ));
    };
    let base = crate::search::settings::base(state).await?;
    let exa = crate::search::Exa::new(&base, &key).map_err(search_failure)?;
    let query = input
        .get("query")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let price = crate::ai::check_search_cap(state, user_id).await?;
    let started = std::time::Instant::now();
    let outcome = exa.search(query).await;
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    match outcome {
        Ok(hits) => {
            crate::ai::log_search(state, user_id, price, duration_ms, None).await;
            to_value(hits)
        }
        Err(error) => {
            let api = search_failure(error);
            crate::ai::log_search(state, user_id, price, duration_ms, Some(api.code())).await;
            Err(api)
        }
    }
}

/// The API error a search failure stands for.
fn search_failure(error: crate::search::SearchError) -> ApiError {
    use crate::search::SearchError;

    match error {
        SearchError::NotConfigured => {
            ApiError::bad_request("search_not_configured", "the Exa search key is not set")
        }
        SearchError::BadQuery(why) => ApiError::bad_request("invalid_search_query", why),
        SearchError::RateLimited => ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "search_rate_limited",
            "Exa is rate limited; try again later",
        ),
        SearchError::Refused(why) => ApiError::new(
            StatusCode::BAD_GATEWAY,
            "search_refused",
            format!("Exa refused the search: {why}"),
        ),
        SearchError::Unavailable(why) => ApiError::new(
            StatusCode::BAD_GATEWAY,
            "search_unavailable",
            format!("Exa could not be reached: {why}"),
        ),
        SearchError::BadResponse(why) => ApiError::new(
            StatusCode::BAD_GATEWAY,
            "search_invalid",
            format!("Exa answered something unreadable: {why}"),
        ),
    }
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
pub(super) fn invalid(why: &str) -> ApiError {
    ApiError::bad_request(
        "invalid_tool_input",
        format!("the tool input is invalid: {why}"),
    )
}

/// One required integer of a validated input.
pub(super) fn integer(input: &Value, name: &str) -> ApiResult<i64> {
    input.get(name).and_then(Value::as_i64).ok_or_else(|| {
        ApiError::bad_request(
            "invalid_tool_input",
            format!("the tool needs an integer {name}"),
        )
    })
}
