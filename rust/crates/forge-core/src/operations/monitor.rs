//! FOR-24 accepted operational policy, version 1. No agent admission limits.
use super::{Env, var};
use crate::canonical::javascript_stringify;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use url::Url;

pub const RETENTION_WARN_SECONDS: f64 = 1_800.;
pub const JOB_PAGE_SECONDS: f64 = 3_600.;
pub const SIGNAL_MAX_AGE_SECONDS: f64 = 120.;
pub const JOB_NAMES: [&str; 6] = [
    "agent.retention",
    "product.retention",
    "workflow.health",
    "calls.sync",
    "issues.retention",
    "inbox.delivery",
];
pub const RUNBOOK_URL: &str =
    "https://github.com/matthieu-pm/forge-app/blob/main/docs/operations/readiness-and-alerts.md";
pub const DEFAULT_JOBS: &str = "agent.retention,product.retention,workflow.health";

/// Numeric operational metadata only; timestamps are epoch milliseconds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    pub key: String,
    pub value: Option<f64>,
    pub observed_at: f64,
    pub since: Option<f64>,
    #[serde(default)]
    pub high_since: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Heartbeat {
    pub key: String,
    pub completed_at: Option<f64>,
    #[serde(default)]
    pub failed_at: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub code: String,
    pub signal: String,
    pub severity: String,
    pub since: Option<f64>,
    pub value: Option<f64>,
    pub threshold: Option<f64>,
}

impl Finding {
    pub fn new(
        code: &str,
        signal: &str,
        severity: &str,
        since: Option<f64>,
        value: Option<f64>,
        threshold: Option<f64>,
    ) -> Self {
        Self {
            code: code.into(),
            signal: signal.into(),
            severity: severity.into(),
            since,
            value,
            threshold,
        }
    }
}

pub struct Input<'a> {
    pub now: f64,
    pub jobs: &'a [String],
    pub heartbeats: &'a [Heartbeat],
    pub samples: &'a [Sample],
    pub required_signals: &'a [String],
}

pub fn environment(env: &Env) -> String {
    if let Some(value) = var(env, "FORGE_ENVIRONMENT") {
        return value.into();
    }
    let vercel = var(env, "VERCEL_ENV");
    if vercel == Some("preview") {
        "staging".into()
    } else if var(env, "NODE_ENV") == Some("production") || vercel == Some("production") {
        "production".into()
    } else {
        "development".into()
    }
}

pub fn evaluate(input: &Input<'_>) -> Vec<Finding> {
    let mut findings = Vec::new();
    let mut add = |code: &str, signal: &str, severity: &str, since, value, threshold| {
        findings.push(Finding::new(
            code, signal, severity, since, value, threshold,
        ));
    };
    for key in input.jobs {
        let heartbeat = input.heartbeats.iter().find(|row| &row.key == key);
        let Some(completed) = heartbeat
            .and_then(|h| h.completed_at)
            .filter(|c| c.is_finite() && *c <= input.now + 5_000.)
        else {
            add("SIGNAL_MISSING", key, "page", None, None, None);
            continue;
        };
        if let Some(failed) = heartbeat.and_then(|h| h.failed_at)
            && failed > completed
        {
            add("JOB_FAILED", key, "page", Some(failed), None, None);
        }
        let age = (input.now - completed) / 1_000.;
        let retention = key.ends_with(".retention");
        if age > JOB_PAGE_SECONDS {
            let code = if retention {
                "SWEEP_STALE"
            } else {
                "JOB_STALE"
            };
            add(
                code,
                key,
                "page",
                Some(completed),
                Some(age),
                Some(JOB_PAGE_SECONDS),
            );
        } else if retention && age > RETENTION_WARN_SECONDS {
            add(
                "SWEEP_STALE",
                key,
                "warning",
                Some(completed),
                Some(age),
                Some(RETENTION_WARN_SECONDS),
            );
        }
    }
    for key in input.required_signals {
        let sample = input.samples.iter().find(|row| &row.key == key);
        let Some((sample, value)) = sample.and_then(|s| {
            s.value
                .filter(|v| v.is_finite() && *v >= 0.)
                .filter(|_| s.observed_at.is_finite() && s.observed_at <= input.now + 5_000.)
                .map(|v| (s, v))
        }) else {
            add("SIGNAL_MISSING", key, "page", None, None, None);
            continue;
        };
        if input.now - sample.observed_at > SIGNAL_MAX_AGE_SECONDS * 1_000. {
            add(
                "SIGNAL_STALE",
                key,
                "page",
                Some(sample.observed_at),
                None,
                Some(SIGNAL_MAX_AGE_SECONDS),
            );
            continue;
        }
        let since = sample.since;
        match key.as_str() {
            "event-age" | "outbox-age" => {
                let code = if key == "event-age" {
                    "EVENT_LAG"
                } else {
                    "OUTBOX_LAG"
                };
                if value > 60. {
                    add(code, key, "page", since, Some(value), Some(60.));
                } else if value > 30. {
                    add(code, key, "warning", since, Some(value), Some(30.));
                }
            }
            "backlog" => {
                if value >= 0.8
                    && let Some(high) = sample.high_since
                    && high <= input.now - 300_000.
                {
                    add(
                        "BACKLOG_HIGH",
                        key,
                        "warning",
                        Some(high),
                        Some(value),
                        Some(0.8),
                    );
                }
            }
            "database-slots" => {
                if value == 0. {
                    add(
                        "DATABASE_SATURATED",
                        key,
                        "page",
                        since,
                        Some(value),
                        Some(0.),
                    );
                }
            }
            _ if key.ends_with("journey") => {
                if value != 1. {
                    add(
                        "SYNTHETIC_FAILED",
                        key,
                        "page",
                        since,
                        Some(value),
                        Some(1.),
                    );
                }
            }
            _ => {
                let threshold = if key == "lease-age" { 300. } else { 3_600. };
                if value > threshold {
                    let code = match key.as_str() {
                        "lease-age" => "LEASE_STALE",
                        "job-age" => "JOB_STALE",
                        _ => "UPLOAD_FAILED",
                    };
                    add(code, key, "page", since, Some(value), Some(threshold));
                }
            }
        }
    }
    findings
}

fn number(value: Option<f64>) -> Value {
    value.map_or(Value::Null, |v| json!(v))
}

/// The delivered alert. Explicit projection: only these fields reach operators.
/// Stable for an episode; warning and page have separate delivery identities.
pub fn envelope(
    finding: &Finding,
    environment: &str,
    source_revision: Option<&str>,
) -> Result<Value, &'static str> {
    if !["development", "staging", "production"].contains(&environment) {
        return Err("Invalid monitor environment.");
    }
    let identity = json!([
        environment,
        finding.code,
        finding.signal,
        finding.severity,
        number(finding.since)
    ]);
    let id = hex::encode(Sha256::digest(javascript_stringify(&identity).as_bytes()));
    let runbook = match source_revision {
        Some(revision) if super::is_hex(revision, 40, false) => {
            RUNBOOK_URL.replacen("/main/", &format!("/{revision}/"), 1)
        }
        _ => RUNBOOK_URL.into(),
    };
    Ok(json!({
        "version": 1,
        "objectiveVersion": 1,
        "id": id,
        "environment": environment,
        "code": finding.code,
        "signal": finding.signal,
        "severity": finding.severity,
        "since": number(finding.since),
        "value": number(finding.value),
        "threshold": number(finding.threshold),
        "runbookUrl": runbook,
    }))
}

const LOOPBACK: [&str; 3] = ["127.0.0.1", "localhost", "[::1]"];

/// WHATWG `URL.hostname`, including brackets around IPv6 literals.
pub fn hostname(url: &Url) -> String {
    match url.host() {
        Some(url::Host::Ipv6(address)) => format!("[{address}]"),
        Some(host) => host.to_string(),
        None => String::new(),
    }
}

/// Validated before any query or lease so monitoring never runs silently.
pub fn destination(env: &Env) -> Result<Url, &'static str> {
    let invalid = "Invalid operator webhook configuration.";
    let url =
        Url::parse(var(env, "FORGE_OPERATIONS_WEBHOOK_URL").unwrap_or("")).map_err(|_| invalid)?;
    let host = hostname(&url);
    let loopback = LOOPBACK.contains(&host.as_str());
    let local = var(env, "FORGE_ENVIRONMENT") == Some("development")
        && var(env, "NODE_ENV") != Some("production")
        && var(env, "VERCEL") != Some("1")
        && loopback;
    let token = var(env, "FORGE_OPERATIONS_WEBHOOK_TOKEN").unwrap_or("");
    if (url.scheme() != "https" && !(local && url.scheme() == "http"))
        || !url.username().is_empty()
        || url.password().is_some_and(|p| !p.is_empty())
        || url.query().is_some_and(|q| !q.is_empty())
        || url.fragment().is_some_and(|f| !f.is_empty())
        || (!local && loopback)
        || !(32..=256).contains(&token.len())
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(invalid);
    }
    Ok(url)
}

pub fn monitored_jobs(env: &Env) -> Result<Vec<String>, &'static str> {
    let jobs: Vec<&str> = var(env, "FORGE_MONITORED_JOBS")
        .unwrap_or(DEFAULT_JOBS)
        .split(',')
        .filter(|s| !s.is_empty())
        .collect();
    if jobs.is_empty() || jobs.iter().any(|key| !JOB_NAMES.contains(key)) {
        return Err("Invalid monitored jobs.");
    }
    let mut unique: Vec<String> = Vec::new();
    for job in jobs {
        if !unique.iter().any(|j| j == job) {
            unique.push(job.into());
        }
    }
    Ok(unique)
}

pub const BASE_SIGNALS: [&str; 5] = [
    "job-age",
    "event-age",
    "lease-age",
    "database-slots",
    "backlog",
];

/// Enabled surfaces must supply a real collector. Until they do, they fail
/// visibly instead of substituting zero or claiming synthetic coverage.
pub fn required_signals(env: &Env) -> Vec<String> {
    let mut signals: Vec<String> = BASE_SIGNALS.iter().map(|s| (*s).into()).collect();
    for (flag, key) in [
        ("FORGE_MONITOR_OUTBOX", "outbox-age"),
        ("FORGE_MONITOR_UPLOADS", "failed-upload-age"),
        ("FORGE_MONITOR_ISSUE_JOURNEY", "issue-journey"),
        ("FORGE_MONITOR_ACCOUNT_JOURNEY", "account-journey"),
    ] {
        if var(env, flag) == Some("true") && !signals.iter().any(|s| s == key) {
            signals.push(key.into());
        }
    }
    signals
}

/// Hourly fallback episode used when SQL receipts are unavailable.
pub fn hourly(now: i64) -> f64 {
    (now.div_euclid(3_600_000) * 3_600_000) as f64
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Delivery {
    pub delivered: u32,
    pub suppressed: u32,
    pub failed: u32,
}

/// The monitor route's JSON result, in the reference's key order.
pub fn result(status: &str, findings: usize, delivery: Delivery) -> Value {
    json!({
        "status": status,
        "findings": findings,
        "delivered": delivery.delivered,
        "suppressed": delivery.suppressed,
        "failed": delivery.failed,
    })
}

pub fn outcome(findings: usize, delivery: Delivery) -> Value {
    let status = if delivery.failed > 0 {
        "delivery-failed"
    } else if findings > 0 {
        "unhealthy"
    } else {
        "healthy"
    };
    result(status, findings, delivery)
}
