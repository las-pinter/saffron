//! The AI layer of Saffron: LLM providers and their prompt and price tables.
//!
//! The crate knows the provider wire formats and the token price table. Storage,
//! the grounding tools, and policy (the monthly cap, the privacy mode) live in
//! the server, so the crate stays free of the database.

pub mod ask;
pub mod call;
pub mod digest;
pub mod discovery;
pub mod outlook;
pub mod pricing;
pub mod prompt;
pub mod provider;
pub mod review;
pub mod scan;

pub use provider::{
    AiError, ChatRequest, ChatResponse, Config, Kind, Message, Role, ToolCall, ToolDef, Usage,
};

/// Adds `value` to `list` unless it is already there, so an ordered list keeps
/// the first appearance of each entry and never repeats one.
pub fn push_once(list: &mut Vec<String>, value: &str) {
    if !list.iter().any(|known| known == value) {
        list.push(value.to_owned());
    }
}
