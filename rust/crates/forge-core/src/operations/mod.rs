//! Operations and observability contracts: operator probes, readiness codes,
//! the FOR-24 monitor policy, service configuration, offline evidence checks
//! and the bounded telemetry projection. No network or database access.
pub mod acceptance;
pub mod check;
pub mod cli;
pub mod config;
pub mod monitor;
pub mod objectives;
pub mod peer;
pub mod readiness;
pub mod rehearsal;
pub mod telemetry;
pub mod time;
mod zod;

use std::collections::HashMap;

/// A bounded failure. It deliberately carries no detail, so provider, database
/// or key text can never reach a response or log through it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fault;

pub type Env = HashMap<String, String>;

pub(crate) fn var<'a>(env: &'a Env, key: &str) -> Option<&'a str> {
    env.get(key).map(String::as_str)
}

/// JavaScript `String.prototype.length`.
pub(crate) fn js_len(value: &str) -> usize {
    value.encode_utf16().count()
}

pub fn is_hex(value: &str, len: usize, case_insensitive: bool) -> bool {
    value.len() == len
        && value.bytes().all(|b| {
            b.is_ascii_digit()
                || (b'a'..=b'f').contains(&b)
                || (case_insensitive && (b'A'..=b'F').contains(&b))
        })
}
