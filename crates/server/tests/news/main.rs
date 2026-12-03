//! News ingestion: the two feeds, the mapping, the dedupe, the schedule, and the
//! read endpoint.

#[path = "../common/mod.rs"]
mod common;
mod google;
mod nasdaq;
mod read;
mod schedule;
mod support;
