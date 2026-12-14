//! Alert rules over HTTP: one rule of each kind, the cooldown, the daily pass, and
//! who may read or change rules.

#[path = "../common/mod.rs"]
mod common;
mod evaluation;
mod market;
mod read;
mod rules;
mod schedule;
mod sources;
mod support;
