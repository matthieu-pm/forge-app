//! Offline, read-only QA entry points (`objectives:check`,
//! `agent:policy:check`). They never load app environment, database or
//! provider credentials and never echo candidate or evidence payloads.
use crate::canonical::javascript_stringify;
use serde_json::{Map, Value, json};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub stdout: Vec<String>,
    pub stderr: Vec<String>,
    pub success: bool,
}

fn json_file(read: &dyn Fn(&str) -> Result<String, ()>, path: &str) -> Result<Value, ()> {
    serde_json::from_str(&read(path)?).map_err(|_| ())
}

/// ECMAScript `String(value)` for JSON values.
fn js_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(_) => javascript_stringify(value),
        Value::Array(items) => items
            .iter()
            .map(|item| {
                if item.is_null() {
                    String::new()
                } else {
                    js_string(item)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

const OBJECTIVES_INVALID: &str = "Invalid objective evidence input. Supply candidate and three valid JSON evidence files; no evidence was accepted.";

pub fn objectives(args: &[String], read: &dyn Fn(&str) -> Result<String, ()>) -> Outcome {
    let mut outcome = Outcome::default();
    let Some((candidate_path, evidence_paths)) =
        args.split_first().filter(|(_, rest)| rest.len() == 3)
    else {
        outcome.stderr.push(
            "Usage: objectives:check <candidate.json> <load.json> <availability.json> <recovery.json>".into(),
        );
        return outcome;
    };
    let invalid = |mut outcome: Outcome| {
        outcome.stderr.push(OBJECTIVES_INVALID.into());
        outcome.success = false;
        outcome
    };
    let Some(candidate) = json_file(read, candidate_path)
        .ok()
        .and_then(|raw| super::objectives::parse_candidate(&raw))
    else {
        return invalid(outcome);
    };
    let mut kinds: Vec<String> = Vec::new();
    let mut failed = false;
    for path in evidence_paths {
        let Ok(raw) = json_file(read, path) else {
            return invalid(outcome);
        };
        let result = super::objectives::assess(&raw, &candidate);
        let kind = match raw.as_object().and_then(|o| o.get("kind")) {
            Some(kind) => js_string(kind),
            None => "unknown".into(),
        };
        if kinds.contains(&kind) {
            failed = true;
        } else {
            kinds.push(kind.clone());
        }
        if result["status"] != "eligible-for-review" {
            failed = true;
        }
        let mut line = Map::new();
        line.insert("kind".into(), json!(kind));
        if let Value::Object(result) = result {
            line.extend(result);
        }
        outcome
            .stdout
            .push(javascript_stringify(&Value::Object(line)));
    }
    if !["load", "availability", "recovery"]
        .iter()
        .all(|k| kinds.iter().any(|seen| seen == k))
    {
        outcome
            .stderr
            .push("Exactly one load, availability and recovery artifact is required.".into());
        failed = true;
    }
    outcome.success = !failed;
    outcome
}

pub fn agent_policy(args: &[String], read: &dyn Fn(&str) -> Result<String, ()>) -> Outcome {
    let mut outcome = Outcome::default();
    let [candidate_path, evidence_path] = args else {
        outcome
            .stderr
            .push("Usage: agent:policy:check <candidate.json> <evidence.json>".into());
        return outcome;
    };
    let parsed = json_file(read, candidate_path)
        .and_then(|raw| crate::agents::policy::candidate(raw).map_err(|_| ()))
        .and_then(|candidate| Ok((candidate, json_file(read, evidence_path)?)));
    let Ok((candidate, evidence)) = parsed else {
        outcome
            .stderr
            .push("Invalid agent policy evidence input; no evidence was accepted.".into());
        return outcome;
    };
    let result = crate::agents::policy::assess(evidence, candidate);
    outcome.stdout.push(javascript_stringify(&result));
    outcome.success = result["status"] != "insufficient-evidence";
    outcome
}
