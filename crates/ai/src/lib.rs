//! The AI layer of Saffron: LLM providers, grounding tools, and analysis.
//!
//! The crate knows the provider wire formats and the token price table. Storage
//! and policy (the monthly cap, the privacy mode) live in the server, so the
//! crate stays free of the database.

pub mod pricing;
pub mod prompt;
pub mod provider;

pub use provider::{AiError, ChatRequest, ChatResponse, Config, Kind, Message, Role};
