//! Parity re-renders an imported conversation from the runtime's stored state
//! and compares it with a transcript read directly from the ledger. The ledger
//! side deliberately does not reuse the materializer's step grouping.
use super::history::{
    ATTACHMENT_PREFIX, DENIED, FINISHED, OMITTED_MARKER, STARTED, UNANSWERED, UNKNOWN_OUTCOME,
    call_id, nested,
};
use super::ledger::Ledger;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transcript {
    /// User text and its attachment count, per turn.
    pub users: Vec<(String, usize)>,
    pub assistant: Vec<String>,
    /// Call ID to (tool name, input).
    pub calls: BTreeMap<String, (String, Value)>,
    /// Call ID to outcome: `result`, `denied` or `missing`.
    pub outcomes: BTreeMap<String, &'static str>,
}

/// Reads the ledger in event order for the imported runs (`runs[omitted..count]`).
pub fn ledger(ledger: &Ledger, omitted: usize, count: usize) -> Transcript {
    let mut transcript = Transcript::default();
    let imported: Vec<_> = ledger.runs.iter().take(count).map(|r| r.id).collect();
    let kept = &imported[omitted.min(imported.len())..];
    let mut outcomes = BTreeMap::new();
    for event in &ledger.events {
        if nested(&event.payload) || !imported.contains(&event.run_id) {
            continue;
        }
        if FINISHED.contains(&event.kind.as_str())
            && let Some(id) = call_id(&event.payload)
        {
            let denied = event.kind == "tool.failed" && event.payload["status"] == "rejected"
                || event.payload["output"]["type"] == "execution-denied";
            outcomes.insert(id.to_owned(), if denied { "denied" } else { "result" });
        }
    }
    for run in kept {
        // (message ID, text, finalized): a final message replaces its deltas;
        // deltas arriving after it are ignored; a repeated final ID is a new text.
        let mut texts: Vec<(String, String, bool)> = vec![];
        for event in ledger.events.iter().filter(|e| e.run_id == *run) {
            let payload = &event.payload;
            match event.kind.as_str() {
                "run.created" if event.source == "forge" => transcript.users.push((
                    payload["message"].as_str().unwrap_or("").to_owned(),
                    payload["attachments"].as_array().map_or(0, Vec::len),
                )),
                "assistant.delta" => {
                    let id = payload["messageId"].as_str().unwrap_or("");
                    let delta = payload["delta"].as_str().unwrap_or("");
                    if let Some(open) = texts.iter_mut().find(|(m, _, done)| m == id && !done) {
                        open.1.push_str(delta);
                    } else if !texts.iter().any(|(m, _, _)| m == id) {
                        texts.push((id.to_owned(), delta.to_owned(), false));
                    }
                }
                "assistant.message" => {
                    let id = payload["messageId"].as_str().unwrap_or("");
                    let content = payload["content"].as_str().unwrap_or("").to_owned();
                    if let Some(open) = texts.iter_mut().find(|(m, _, done)| m == id && !done) {
                        *open = (id.to_owned(), content, true);
                    } else {
                        texts.push((id.to_owned(), content, true));
                    }
                }
                _ => {}
            }
        }
        transcript.assistant.extend(
            texts
                .into_iter()
                .map(|(_, t, _)| t)
                .filter(|t| !t.is_empty()),
        );
    }
    // A call belongs to the turn where it first appears; its name and input
    // may come from any imported event.
    let mut first = BTreeMap::new();
    let mut calls: BTreeMap<String, (String, Value)> = BTreeMap::new();
    for event in ledger
        .events
        .iter()
        .filter(|e| imported.contains(&e.run_id))
    {
        let kind = event.kind.as_str();
        if nested(&event.payload) || !(STARTED.contains(&kind) || FINISHED.contains(&kind)) {
            continue;
        }
        let Some(id) = call_id(&event.payload) else {
            continue;
        };
        first.entry(id.to_owned()).or_insert(event.run_id);
        let entry = calls
            .entry(id.to_owned())
            .or_insert((String::new(), serde_json::json!({})));
        if let Some(name) = event.payload["toolName"].as_str()
            && (entry.0.is_empty() || STARTED.contains(&kind))
        {
            entry.0 = name.to_owned();
        }
        if STARTED.contains(&kind) && event.payload["input"].is_object() {
            entry.1 = event.payload["input"].clone();
        }
    }
    transcript.calls = calls
        .into_iter()
        .filter(|(id, _)| first.get(id).is_some_and(|run| kept.contains(run)))
        .collect();
    for id in transcript.calls.keys() {
        transcript
            .outcomes
            .insert(id.clone(), outcomes.get(id).copied().unwrap_or("missing"));
    }
    transcript
}

/// Renders the runtime's continuation history into the same shape.
pub fn runtime(history: &[Value]) -> Transcript {
    let mut transcript = Transcript::default();
    for message in history {
        match message["role"].as_str() {
            Some("user") => {
                let (text, attachments) = match &message["content"] {
                    Value::String(text) => (text.clone(), 0),
                    Value::Array(parts) => {
                        let texts: Vec<_> = parts
                            .iter()
                            .filter(|p| p["type"] == "text")
                            .filter_map(|p| p["text"].as_str())
                            .filter(|t| *t != OMITTED_MARKER)
                            .collect();
                        let placeholders = texts
                            .iter()
                            .skip(1)
                            .filter(|t| t.starts_with(ATTACHMENT_PREFIX))
                            .count();
                        let files = parts.iter().filter(|p| p["type"] == "file").count();
                        (
                            texts.first().copied().unwrap_or("").to_owned(),
                            files + placeholders,
                        )
                    }
                    _ => (String::new(), 0),
                };
                transcript.users.push((text, attachments));
            }
            Some("assistant") => {
                for part in message["content"].as_array().into_iter().flatten() {
                    match part["type"].as_str() {
                        Some("text") => transcript
                            .assistant
                            .push(part["text"].as_str().unwrap_or("").to_owned()),
                        Some("tool-call") => {
                            transcript.calls.insert(
                                part["toolCallId"].as_str().unwrap_or("").to_owned(),
                                (
                                    part["toolName"].as_str().unwrap_or("").to_owned(),
                                    part["input"].clone(),
                                ),
                            );
                        }
                        _ => {}
                    }
                }
                if let Some(text) = message["content"].as_str() {
                    transcript.assistant.push(text.to_owned());
                }
            }
            Some("tool") => {
                for part in message["content"].as_array().into_iter().flatten() {
                    let output = &part["output"];
                    let outcome = if output["type"] == "error-text"
                        && output["value"] == UNKNOWN_OUTCOME
                        || output["type"] == "execution-denied" && output["reason"] == UNANSWERED
                    {
                        "missing"
                    } else if output["type"] == "execution-denied"
                        && (output["reason"] == DENIED || output.get("reason").is_some())
                    {
                        "denied"
                    } else {
                        "result"
                    };
                    transcript.outcomes.insert(
                        part["toolCallId"].as_str().unwrap_or("").to_owned(),
                        outcome,
                    );
                }
            }
            _ => {}
        }
    }
    transcript
}

/// The first difference, as a short operator-facing description.
pub fn compare(expected: &Transcript, actual: &Transcript) -> Option<String> {
    if expected.users.len() != actual.users.len() {
        return Some(format!(
            "user turns: ledger {} runtime {}",
            expected.users.len(),
            actual.users.len()
        ));
    }
    if let Some(i) = (0..expected.users.len()).find(|i| expected.users[*i] != actual.users[*i]) {
        return Some(format!("user turn {i} differs"));
    }
    if expected.assistant != actual.assistant {
        let i = expected
            .assistant
            .iter()
            .zip(&actual.assistant)
            .position(|(a, b)| a != b)
            .unwrap_or(expected.assistant.len().min(actual.assistant.len()));
        return Some(format!(
            "assistant text {i} differs (ledger {}, runtime {})",
            expected.assistant.len(),
            actual.assistant.len()
        ));
    }
    if expected.calls != actual.calls {
        let id = expected
            .calls
            .keys()
            .chain(actual.calls.keys())
            .find(|id| expected.calls.get(*id) != actual.calls.get(*id))
            .cloned()
            .unwrap_or_default();
        return Some(format!("tool call {id} differs"));
    }
    if expected.outcomes != actual.outcomes {
        let id = expected
            .outcomes
            .keys()
            .find(|id| expected.outcomes.get(*id) != actual.outcomes.get(*id))
            .cloned()
            .unwrap_or_default();
        return Some(format!("tool outcome {id} differs"));
    }
    None
}
