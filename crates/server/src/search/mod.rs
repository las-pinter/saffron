//! Web search for the AI features.

mod exa;
pub mod settings;

pub use exa::{
    Exa, LIVE_URL, MAX_EXCERPT_CHARS, MAX_QUERY_CHARS, MAX_RESULTS, SearchError, SearchHit,
};
