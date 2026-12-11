//! Staging-only operational and observability acceptance. Probe authority is
//! deployment-local and time-bound; no database, model, file or domain
//! mutation happens on the observability path.
use super::Fault;
use super::{Env, js_len, peer::Staging, telemetry, time, var};
use serde_json::{Map, Value, json};

/// Synthetic values only. They are placed in failures to prove diagnostics
/// cannot serialize payloads.
pub const FIXTURES: [&str; 3] = [
    "sk-for29-synthetic-token-do-not-log",
    "FOR29 synthetic private transcript do not log",
    "https://fixture.invalid/file?signature=for29-synthetic-private",
];
const ENVELOPE: [&str; 4] = ["correlationId", "requestId", "commandId", "runId"];

/// `operationsAcceptance`/`handleObservabilityAcceptance` outer gate: POST,
/// staging, the expected project and an expiry at most two hours away.
pub fn staging_gate(method: &str, env: &Env, service: &str, expires_key: &str, now: i64) -> bool {
    let expires = var(env, expires_key).and_then(time::parse);
    method == "POST"
        && var(env, "FORGE_ENVIRONMENT") == Some("staging")
        && var(env, "VERCEL_PROJECT_ID") == Some(Staging::project_id(service))
        && expires.is_some_and(|e| e <= now + 7_200_000)
}

pub fn health_check_schema(env: &Env) -> Result<&str, &'static str> {
    let schema = var(env, "FORGE_OPERATIONS_CHECK_SCHEMA").unwrap_or("");
    match schema.strip_prefix("for30_") {
        Some(rest) if super::is_hex(rest, 32, false) => Ok(schema),
        _ => Err("Invalid isolated operations schema."),
    }
}

/// Isolated synthetic operator receiver: validates a bounded, source-pinned
/// page and returns the receipt line to log plus the probe reply.
pub fn receive_operator_alert(
    body: &str,
    env: &Env,
    challenge: &str,
) -> Result<(Value, Value), Fault> {
    if js_len(body) > 2_048 {
        return Err(Fault);
    }
    let alert: Value = serde_json::from_str(body).map_err(|_| Fault)?;
    let revision = var(env, "FORGE_SOURCE_REVISION").unwrap_or("");
    let id = alert["id"].as_str().unwrap_or("");
    if alert["version"] != json!(1)
        || alert["objectiveVersion"] != json!(1)
        || !super::is_hex(id, 64, false)
        || alert["environment"] != "staging"
        || alert["code"] != "SWEEP_STALE"
        || alert["signal"] != "agent.retention"
        || alert["severity"] != "page"
        || !super::is_hex(revision, 40, false)
        || alert["runbookUrl"]
            != format!(
                "https://github.com/matthieu-pm/forge-app/blob/{revision}/docs/operations/readiness-and-alerts.md"
            )
    {
        return Err(Fault);
    }
    let mut receipt = Map::new();
    receipt.insert("event".into(), json!("operator.test-alert.received"));
    receipt.insert("id".into(), json!(id));
    receipt.insert("code".into(), json!("SWEEP_STALE"));
    receipt.insert("signal".into(), json!("agent.retention"));
    receipt.insert("severity".into(), json!("page"));
    receipt.insert("runbookUrl".into(), alert["runbookUrl"].clone());
    receipt.insert("sourceRevision".into(), json!(revision));
    if let Some(deployment) = var(env, "VERCEL_DEPLOYMENT_ID") {
        receipt.insert("deploymentId".into(), json!(deployment));
    }
    Ok((
        Value::Object(receipt),
        json!({"challenge": challenge, "accepted": true, "id": id}),
    ))
}

/// Exactly the four correlation identifiers, in their reviewed order.
pub fn envelope(value: &Value) -> Result<Value, Fault> {
    let object = value.as_object().ok_or(Fault)?;
    if object.len() != ENVELOPE.len()
        || ENVELOPE.iter().any(|k| {
            !object
                .get(*k)
                .and_then(Value::as_str)
                .is_some_and(telemetry::valid_id)
        })
    {
        return Err(Fault);
    }
    Ok(Value::Object(
        ENVELOPE
            .iter()
            .map(|k| ((*k).into(), object[*k].clone()))
            .collect(),
    ))
}

pub fn deployment_id(value: Option<&str>) -> Option<&str> {
    value.filter(|d| {
        d.strip_prefix("dpl_").is_some_and(|r| {
            (1..=100).contains(&r.len()) && r.bytes().all(|b| b.is_ascii_alphanumeric())
        })
    })
}

/// `{deploymentId, sourceRevision}` with malformed values replaced by null.
pub fn identity(deployment: Option<&str>, revision: Option<&str>) -> Value {
    json!({
        "deploymentId": deployment_id(deployment),
        "sourceRevision": revision.filter(|r| super::is_hex(r, 40, true)),
    })
}

pub fn env_identity(env: &Env) -> Value {
    identity(
        var(env, "VERCEL_DEPLOYMENT_ID"),
        var(env, "FORGE_SOURCE_REVISION"),
    )
}

/// A failure carrying the injected synthetic payload. Only its code reaches
/// telemetry; the payload fields are never read by the transport.
pub struct SyntheticFailure {
    pub code: &'static str,
    pub payload: [&'static str; 3],
}
impl telemetry::Failure for SyntheticFailure {
    fn code(&self) -> Option<&str> {
        Some(self.code)
    }
}

/// Runtime half: fail one synthetic issue-worker execution inside the
/// caller's correlation and report only the bounded outcome.
pub async fn fail_synthetic_issue_write(envelope: Value) -> Value {
    let mut correlation = telemetry::Correlation::default();
    for key in ENVELOPE {
        if let Some(value) = envelope[key].as_str() {
            correlation.set(key, value);
        }
    }
    telemetry::with_correlation(correlation, async {
        let result: Result<(), SyntheticFailure> =
            telemetry::observe_operation("runtime.issue-worker", Default::default(), async {
                Err(SyntheticFailure {
                    code: "WORKER_EXECUTION_FAILED",
                    payload: FIXTURES,
                })
            })
            .await;
        debug_assert!(result.is_err());
        json!({"outcome": "failed", "errorCode": "WORKER_EXECUTION_FAILED", "envelope": envelope})
    })
    .await
}

/// Validates the runtime worker's report against the dispatched envelope.
pub fn confirmed(worker: &Value, dispatched: &Value) -> bool {
    worker["outcome"] == "failed"
        && worker["errorCode"] == "WORKER_EXECUTION_FAILED"
        && envelope(&worker["envelope"]).is_ok_and(|e| &e == dispatched)
}
