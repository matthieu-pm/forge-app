//! FOR-28 database release rehearsal: reviewed identifiers and inputs only.
use super::{Env, js_len, time, var};
use regex::Regex;
use std::sync::LazyLock;

pub const MIGRATION_LOCK_ID: i64 = 646_735_021;
pub const VERSIONS: [&str; 3] = ["old", "bridge", "new"];

pub fn schema(run_id: &str) -> Result<String, &'static str> {
    static RUN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$")
            .unwrap()
    });
    if !RUN.is_match(run_id) {
        return Err("A lowercase random UUID v4 rehearsal run ID is required.");
    }
    Ok(format!("for28_{}", run_id.replace('-', "")))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Input {
    pub id: f64,
    pub value: Option<String>,
}

/// Rejects identifiers and values before any query is issued.
pub fn validate(version: &str, input: &Input) -> Result<i32, &'static str> {
    let id = input.id;
    if !VERSIONS.contains(&version)
        || id.fract() != 0.
        || !id.is_finite()
        || !(1. ..=1000.).contains(&id)
        || input
            .value
            .as_deref()
            .is_some_and(|v| !(1..=200).contains(&js_len(v)))
    {
        return Err("Invalid rehearsal input.");
    }
    Ok(id as i32)
}

pub fn column(version: &str) -> &'static str {
    if version == "new" {
        "value_v2"
    } else {
        "legacy_value"
    }
}

pub fn expression(version: &str) -> &'static str {
    match version {
        "bridge" => "coalesce(value_v2,legacy_value)",
        "new" => "value_v2",
        _ => "legacy_value",
    }
}

/// Staging-only, expiring, run-bound access; disabled without all settings.
pub fn enabled(env: &Env, now: i64) -> bool {
    let expiry = var(env, "FORGE_DB_REHEARSAL_EXPIRES_AT").and_then(time::parse);
    var(env, "FORGE_ENVIRONMENT") == Some("staging")
        && var(env, "VERCEL_PROJECT_ID") == Some(super::peer::Staging::web_project_id())
        && schema(var(env, "FORGE_DB_REHEARSAL_RUN_ID").unwrap_or("")).is_ok()
        && var(env, "FORGE_DB_REHEARSAL_VERSION").is_some_and(|v| VERSIONS.contains(&v))
        // NaN compares false in the reference, leaving expiry to the probe check.
        && expiry.is_none_or(|e| e <= now + 2 * 60 * 60 * 1000)
}

/// ECMAScript `Number(string)` for query parameters (`Number(null)` is 0).
pub fn js_number(value: Option<&str>) -> f64 {
    let Some(value) = value else { return 0. };
    let text = crate::text::trim(value);
    if text.is_empty() {
        return 0.;
    }
    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0o", 8),
        ("0O", 8),
        ("0b", 2),
        ("0B", 2),
    ] {
        if let Some(digits) = text.strip_prefix(prefix) {
            return if !digits.is_empty() && digits.chars().all(|c| c.is_digit(radix)) {
                digits.chars().fold(0f64, |n, c| {
                    n * f64::from(radix) + f64::from(c.to_digit(radix).unwrap())
                })
            } else {
                f64::NAN
            };
        }
    }
    match text {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    static DECIMAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[+-]?([0-9]+\.?[0-9]*|\.[0-9]+)([eE][+-]?[0-9]+)?$").unwrap()
    });
    if DECIMAL.is_match(text) {
        text.parse().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}
