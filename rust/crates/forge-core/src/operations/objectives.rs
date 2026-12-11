//! FOR-24 decision/evidence contract only. No runtime admission or SLA claim.
//! Eligibility is not release approval or authentication of measurements.
use super::zod::{Parser, Rule};
use serde_json::{Value, json};

pub const VERSION: u32 = 1;
pub const WORKLOAD_ID: &str = "launch-v1";

/// `(section, status, reference)`; every section must be accepted.
pub const DECISIONS: [(&str, &str); 3] = [
    ("targets", "accepted"),
    ("workloadAndMeasurements", "accepted"),
    ("capacity", "accepted"),
];

pub const CORE_SUCCESS_RATIO: f64 = 0.995;
pub const AVAILABILITY_WINDOW_SECONDS: f64 = 7. * 24. * 60. * 60.;
pub const LIST_P95_MS: f64 = 500.;
pub const WRITE_P95_MS: f64 = 1_000.;
pub const NOTIFICATION_MAX_SECONDS: f64 = 60.;
pub const RECOVERY_POINT_SECONDS: f64 = 3_600.;
pub const RECOVERY_TIME_SECONDS: f64 = 14_400.;

pub const WORKLOAD: [(&str, f64); 16] = [
    ("workspaces", 100.),
    ("accounts", 1_000.),
    ("teams", 500.),
    ("issues", 100_000.),
    ("comments", 1_000_000.),
    ("documents", 10_000.),
    ("fileBytes", 100_000_000_000.),
    ("concurrentClients", 100.),
    ("requestsPerSecond", 50.),
    ("readPercent", 80.),
    ("agentTurns", 20.),
    ("uploads", 4.),
    ("importExportJobs", 2.),
    ("notificationsPerMinute", 100.),
    ("syncJobs", 2.),
    ("retentionSweeps", 1.),
];
pub const REGIONS: [(&str, &str); 4] = [
    ("web", "iad1"),
    ("runtime", "iad1"),
    ("database", "eu-west-2"),
    ("objects", "London"),
];
const CORE_OPERATIONS: [&str; 7] = [
    "auth-session",
    "issue-list",
    "issue-get",
    "issue-create",
    "issue-update",
    "issue-comment",
    "workspace-team-read",
];
const LATENCY_OPERATIONS: [&str; 4] = [
    "issue-list",
    "issue-create",
    "issue-update",
    "issue-comment",
];
const CLIENT_REGIONS: [&str; 2] = ["Paris", "Virginia"];
const ENVIRONMENT_KEYS: [&str; 8] = [
    "name",
    "webDeploymentId",
    "runtimeDeploymentId",
    "databaseIdentity",
    "schemaFingerprint",
    "storageIdentity",
    "configuration",
    "regions",
];

fn label(p: &mut Parser, v: Option<&Value>) -> Option<Value> {
    p.label(v)
}
fn sha(p: &mut Parser, v: Option<&Value>) -> Option<Value> {
    p.hex(v, 40)
}
fn checksum(p: &mut Parser, v: Option<&Value>) -> Option<Value> {
    p.hex(v, 64)
}
fn count(p: &mut Parser, v: Option<&Value>) -> Option<Value> {
    p.count(v, false)
}
fn duration(p: &mut Parser, v: Option<&Value>) -> Option<Value> {
    p.duration(v)
}
fn datetime(p: &mut Parser, v: Option<&Value>) -> Option<Value> {
    p.datetime(v)
}
fn artifact(p: &mut Parser, v: Option<&Value>) -> Option<Value> {
    p.object(v, &[("reference", &label), ("sha256", &checksum)])
}
fn environment(p: &mut Parser, v: Option<&Value>) -> Option<Value> {
    p.object(
        v,
        &[
            ("name", &label),
            ("webDeploymentId", &label),
            ("runtimeDeploymentId", &label),
            ("databaseIdentity", &label),
            ("schemaFingerprint", &checksum),
            ("storageIdentity", &label),
            ("configuration", &artifact),
            ("regions", &|p, v| {
                p.object(
                    v,
                    &[
                        ("web", &label),
                        ("runtime", &label),
                        ("database", &label),
                        ("objects", &label),
                    ],
                )
            }),
        ],
    )
}
fn workload(p: &mut Parser, v: Option<&Value>) -> Option<Value> {
    let dimensions: Vec<(&str, Rule<'_>)> = WORKLOAD
        .iter()
        .map(|(k, _)| (*k, &count as Rule<'_>))
        .collect();
    p.object(
        v,
        &[
            ("manifest", &artifact),
            ("runnerRevision", &sha),
            ("dimensions", &|p, v| p.object(v, &dimensions)),
        ],
    )
}
fn objective_version(p: &mut Parser, v: Option<&Value>) -> Option<Value> {
    p.literal(v, &json!(VERSION))
}
fn workload_id(p: &mut Parser, v: Option<&Value>) -> Option<Value> {
    p.literal(v, &json!(WORKLOAD_ID))
}
fn positive(p: &mut Parser, v: Option<&Value>) -> Option<Value> {
    p.count(v, true)
}
fn latency(p: &mut Parser, v: Option<&Value>) -> Option<Value> {
    p.array(v, &cohort)
}
fn data_loss(p: &mut Parser, v: Option<&Value>) -> Option<Value> {
    p.object(
        v,
        &[
            ("database", &duration),
            ("objects", &duration),
            ("deletionJournal", &duration),
        ],
    )
}
fn operations(p: &mut Parser, v: Option<&Value>) -> Option<Value> {
    let fields: Vec<(&str, Rule<'_>)> = CORE_OPERATIONS
        .iter()
        .map(|k| (*k, &request_result as Rule<'_>))
        .collect();
    p.object(v, &fields)
}
fn base() -> Vec<(&'static str, Rule<'static>)> {
    vec![
        ("objectiveVersion", &objective_version),
        ("workloadId", &workload_id),
        ("sourceRevision", &sha),
        ("operator", &label),
        ("startedAt", &datetime),
        ("endedAt", &datetime),
        ("rawMeasurements", &artifact),
        ("exclusions", &artifact),
        ("environment", &environment),
        ("workload", &workload),
    ]
}

fn request_result(p: &mut Parser, v: Option<&Value>) -> Option<Value> {
    let before = p.issues.len();
    let parsed = p.object(v, &[("attempts", &positive), ("failures", &count)]);
    let aborted = p.issues[before..].iter().any(|i| i.aborts);
    if aborted {
        return None;
    }
    let object = v.and_then(Value::as_object)?;
    let (attempts, failures) = (object["attempts"].as_f64()?, object["failures"].as_f64()?);
    if failures > attempts {
        p.issue("Invalid failure count".into(), false);
        return None;
    }
    parsed
}

fn cohort(p: &mut Parser, v: Option<&Value>) -> Option<Value> {
    p.object(
        v,
        &[
            ("clientRegion", &|p, v| p.option(v, &CLIENT_REGIONS)),
            ("operation", &|p, v| p.option(v, &LATENCY_OPERATIONS)),
            ("samples", &count),
            ("p95Ms", &duration),
        ],
    )
}

fn evidence(p: &mut Parser, raw: &Value) -> Option<Value> {
    let Value::Object(object) = raw else {
        p.issue(
            format!(
                "Invalid input: expected object, received {}",
                super::zod::received(Some(raw))
            ),
            true,
        );
        return None;
    };
    let kind = object.get("kind").and_then(Value::as_str);
    let kind_rule = |p: &mut Parser, v: Option<&Value>| p.literal(v, &json!(kind));
    let mut fields: Vec<(&str, Rule<'_>)> = base();
    fields.push(("kind", &kind_rule));
    match kind {
        Some("load") => fields.extend([
            ("steadySeconds", &duration as Rule<'_>),
            ("warmupSeconds", &duration),
            ("burstSeconds", &duration),
            ("burstRequestsPerSecond", &count),
            ("achievedRequestsPerSecond", &duration),
            ("droppedIterations", &count),
            ("latency", &latency),
            ("notificationSamples", &positive),
            ("notificationMaxSeconds", &duration),
            ("failureExercises", &artifact),
        ]),
        Some("availability") => fields.push(("operations", &operations)),
        Some("recovery") => fields.extend([
            ("incidentStartedAt", &datetime as Rule<'_>),
            ("validatedServiceRestoredAt", &datetime),
            ("dataLossSeconds", &data_loss),
            ("reconciliation", &artifact),
        ]),
        _ => {
            p.at("kind", |p| {
                p.issue(
                    "Invalid discriminator value. Expected 'load' | 'availability' | 'recovery'"
                        .into(),
                    true,
                )
            });
            return None;
        }
    }
    p.object(Some(raw), &fields)
}

fn candidate(p: &mut Parser, raw: &Value) -> Option<Value> {
    p.object(
        Some(raw),
        &[("sourceRevision", &sha), ("environment", &environment)],
    )
}

/// `serviceCandidateSchema.parse`: the independently recorded identity.
pub fn parse_candidate(raw: &Value) -> Option<Value> {
    let mut parser = Parser::new();
    candidate(&mut parser, raw).filter(|_| parser.problems().is_empty())
}

fn millis(value: &Value) -> i64 {
    value
        .as_str()
        .and_then(|s| s.parse::<chrono::DateTime<chrono::Utc>>().ok())
        .map_or(0, |d| d.timestamp_millis())
}

fn result(status: &str, problems: Vec<String>) -> Value {
    json!({"status": status, "problems": problems})
}

/// `assessServiceEvidence`. Use only with trusted QA artifacts.
pub fn assess(raw: &Value, expected: &Value) -> Value {
    let mut parser = Parser::new();
    let Some(evidence) = evidence(&mut parser, raw) else {
        return result("insufficient-evidence", parser.problems());
    };
    let Some(expected) = candidate(&mut Parser::new(), expected) else {
        return result(
            "insufficient-evidence",
            vec!["Missing or invalid independently recorded candidate identity".into()],
        );
    };
    let mut problems: Vec<String> = Vec::new();
    if evidence["sourceRevision"] != expected["sourceRevision"] {
        problems.push("Source revision does not match the candidate".into());
    }
    for key in ENVIRONMENT_KEYS {
        let (value, actual) = (&expected["environment"][key], &evidence["environment"][key]);
        let matches = match value {
            Value::Object(fields) => fields.iter().all(|(field, entry)| &actual[field] == entry),
            _ => actual == value,
        };
        if !matches {
            problems.push(format!("Candidate environment mismatch: {key}"));
        }
    }
    for (section, status) in DECISIONS {
        if status != "accepted" {
            problems.push(format!("{section} is not accepted"));
        }
    }
    let (start, end) = (millis(&evidence["startedAt"]), millis(&evidence["endedAt"]));
    if end <= start {
        problems.push("Evidence window must have positive duration".into());
    }
    for (key, value) in WORKLOAD {
        if evidence["workload"]["dimensions"][key].as_f64() != Some(value) {
            problems.push(format!("Workload mismatch: {key}"));
        }
    }
    for (key, value) in REGIONS {
        if evidence["environment"]["regions"][key] != value {
            problems.push(format!("Region mismatch: {key}"));
        }
    }
    let n = |key: &str| evidence[key].as_f64().unwrap_or(0.);
    let kind = evidence["kind"].as_str().unwrap_or("");
    let window = (end - start) as f64;
    let cohorts_list = evidence["latency"].as_array().cloned().unwrap_or_default();
    if kind == "load" {
        if n("warmupSeconds") < 600.
            || n("steadySeconds") < 3_600.
            || n("burstSeconds") < 300.
            || n("burstRequestsPerSecond") != 100.
            || window < (n("warmupSeconds") + n("steadySeconds") + n("burstSeconds")) * 1_000.
        {
            problems.push("Incomplete warm-up, steady or burst observation".into());
        }
        for region in CLIENT_REGIONS {
            for operation in LATENCY_OPERATIONS {
                let cohorts: Vec<_> = cohorts_list
                    .iter()
                    .filter(|row| row["clientRegion"] == region && row["operation"] == operation)
                    .collect();
                if cohorts.len() != 1 || cohorts[0]["samples"].as_f64().unwrap_or(0.) < 1_000. {
                    problems.push(format!(
                        "Missing, duplicate or undersampled cohort: {region}/{operation}"
                    ));
                }
            }
        }
    }
    if kind == "availability" && window != AVAILABILITY_WINDOW_SECONDS * 1_000. {
        problems
            .push("Availability aggregate must cover exactly one rolling seven-day window".into());
    }
    if kind == "recovery" {
        let incident = millis(&evidence["incidentStartedAt"]);
        let restored = millis(&evidence["validatedServiceRestoredAt"]);
        if incident < start || restored < incident || restored > end {
            problems.push("Recovery timestamps are inconsistent with the evidence window".into());
        }
    }
    if !problems.is_empty() {
        return result("insufficient-evidence", problems);
    }
    match kind {
        "load" => {
            if n("droppedIterations") > 0. || n("achievedRequestsPerSecond") < 50. {
                problems.push("Offered load was dropped or not achieved".into());
            }
            for cohort in &cohorts_list {
                let limit = if cohort["operation"] == "issue-list" {
                    LIST_P95_MS
                } else {
                    WRITE_P95_MS
                };
                if cohort["p95Ms"].as_f64().unwrap_or(0.) > limit {
                    problems.push(format!(
                        "Latency budget exceeded: {}/{}",
                        cohort["clientRegion"].as_str().unwrap_or(""),
                        cohort["operation"].as_str().unwrap_or("")
                    ));
                }
            }
            if n("notificationMaxSeconds") > NOTIFICATION_MAX_SECONDS {
                problems.push("Notification delivery budget exceeded".into());
            }
        }
        "availability" => {
            for operation in CORE_OPERATIONS {
                let row = &evidence["operations"][operation];
                let (attempts, failures) = (
                    row["attempts"].as_f64().unwrap_or(1.),
                    row["failures"].as_f64().unwrap_or(0.),
                );
                if 1. - failures / attempts < CORE_SUCCESS_RATIO {
                    problems.push(format!("Core success budget failed: {operation}"));
                }
            }
        }
        _ => {
            let loss = &evidence["dataLossSeconds"];
            if ["database", "objects", "deletionJournal"]
                .iter()
                .any(|k| loss[k].as_f64().unwrap_or(0.) > RECOVERY_POINT_SECONDS)
            {
                problems.push("Recovery point budget exceeded".into());
            }
            if (millis(&evidence["validatedServiceRestoredAt"])
                - millis(&evidence["incidentStartedAt"])) as f64
                > RECOVERY_TIME_SECONDS * 1_000.
            {
                problems.push("Recovery time budget exceeded".into());
            }
        }
    }
    result(
        if problems.is_empty() {
            "eligible-for-review"
        } else {
            "budget-failed"
        },
        problems,
    )
}
