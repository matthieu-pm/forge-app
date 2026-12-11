//! Rebuilds model history from the application's public event ledger. EVE's
//! private session state (compaction summaries, reasoning, provider item IDs)
//! is not readable here, so the ledger transcript is the only source.
use super::ledger::{Ledger, RunRow};
use forge_core::canonical::javascript_stringify;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// Serialized history without inline attachment bytes. Keeps the imported
/// context near the native compaction threshold instead of the request limit.
pub const TEXT_BUDGET: usize = 512 * 1024;
/// A single newest turn may exceed the text budget up to this hard cap.
pub const TURN_LIMIT: usize = 2 * 1024 * 1024;
/// Base64 bytes of historical attachments carried inline, newest first.
pub const ATTACHMENT_BUDGET: usize = 2 * 1024 * 1024;
pub const OMITTED_MARKER: &str = "[Earlier messages in this conversation were not carried over when it moved to the new agent runtime.]";
pub const ATTACHMENT_PREFIX: &str = "[Attachment from the earlier conversation is not included:";
pub const UNKNOWN_OUTCOME: &str = "The previous run ended before this tool's outcome could be confirmed. Check the current state before repeating the action.";
pub const UNANSWERED: &str = "The question was not answered before the conversation continued.";
pub const DENIED: &str = "The user denied this action.";
const FAILED_TEXT: &str = "The tool execution failed.";

pub const STARTED: &[&str] = &[
    "tool.started",
    "code.started",
    "file.search.started",
    "file.patch.proposed",
];
pub const FINISHED: &[&str] = &[
    "tool.completed",
    "tool.failed",
    "code.completed",
    "file.search.completed",
    "file.read",
    "file.patch.applied",
];

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub turns: usize,
    pub omitted_turns: usize,
    pub messages: usize,
    pub tool_calls: usize,
    pub unresolved_calls: usize,
    pub unanswered_questions: usize,
    pub denied_calls: usize,
    pub attachments_inline: usize,
    pub attachments_omitted: usize,
    pub text_bytes: usize,
    pub attachment_bytes: usize,
}
pub struct Materialized {
    pub history: Vec<Value>,
    pub stats: Stats,
}
/// Attachment bytes resolved by the caller, keyed by attachment ID. `Err`
/// carries the reason a byte read failed; absent IDs were not requested.
pub type Bytes = HashMap<Uuid, Result<String, &'static str>>;

#[derive(Debug, PartialEq, Eq)]
pub struct Invalid(pub &'static str);

pub fn nested(payload: &Value) -> bool {
    payload.get("programCallId").is_some()
}
pub fn call_id(payload: &Value) -> Option<&str> {
    payload["callId"].as_str().filter(|id| !id.is_empty())
}
fn output(kind: &str, payload: &Value) -> Value {
    if kind == "tool.failed" {
        if payload["status"] == "rejected" {
            return json!({"type":"execution-denied","reason":DENIED});
        }
        return json!({"type":"error-text","value":payload["error"].as_str().unwrap_or(FAILED_TEXT)});
    }
    let value = &payload["output"];
    match value["type"].as_str() {
        Some("text" | "error-text") if value["value"].is_string() => {
            json!({"type":value["type"],"value":value["value"]})
        }
        Some("json" | "error-json") if value.get("value").is_some() => {
            json!({"type":value["type"],"value":value["value"]})
        }
        Some("execution-denied") => {
            json!({"type":"execution-denied","reason":value["reason"].as_str().unwrap_or(DENIED)})
        }
        Some("content") if value.get("value").is_some() => {
            json!({"type":"json","value":value["value"]})
        }
        _ => {
            json!({"type":"json","value":if value.is_null() { Value::Null } else { value.clone() }})
        }
    }
}
struct Call {
    name: String,
    input: Value,
}
enum Item {
    Text(String),
    Pending(String),
    Call(String),
    Result(String),
}
struct Turn {
    message: String,
    attachments: Vec<Value>,
    messages: Vec<Value>,
}
fn tool_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Builds the conversation in run order. Tool results are attached right
/// after the assistant step that called them, including answers that EVE
/// delivered in a later run. Calls without a ledger result get an explicit,
/// non-retrying outcome, matching 3b5v's interrupted-history rule.
pub fn materialize(ledger: &Ledger, bytes: &Bytes) -> Result<Materialized, Invalid> {
    let mut calls: HashMap<String, Call> = HashMap::new();
    let mut results: HashMap<String, Value> = HashMap::new();
    for event in &ledger.events {
        if nested(&event.payload) {
            continue;
        }
        let Some(id) = call_id(&event.payload) else {
            if STARTED.contains(&event.kind.as_str()) || FINISHED.contains(&event.kind.as_str()) {
                return Err(Invalid("tool-call-without-id"));
            }
            continue;
        };
        if STARTED.contains(&event.kind.as_str()) {
            let call = calls.entry(id.into()).or_insert(Call {
                name: String::new(),
                input: json!({}),
            });
            if let Some(name) = event.payload["toolName"].as_str() {
                call.name = name.into();
            }
            if event.payload["input"].is_object() {
                call.input = event.payload["input"].clone();
            }
        } else if FINISHED.contains(&event.kind.as_str()) {
            results.insert(id.into(), output(&event.kind, &event.payload));
            if let Some(name) = event.payload["toolName"].as_str() {
                let call = calls.entry(id.into()).or_insert(Call {
                    name: String::new(),
                    input: json!({}),
                });
                if call.name.is_empty() {
                    call.name = name.into();
                }
            }
        }
    }
    if calls.len() > 100_000 {
        return Err(Invalid("too-many-tool-calls"));
    }
    let mut stats = Stats::default();
    let mut emitted = HashSet::new();
    let mut turns = Vec::new();
    for run in &ledger.runs {
        turns.push(turn(
            ledger,
            run,
            &calls,
            &results,
            &mut emitted,
            &mut stats,
        )?);
    }
    stats.turns = turns.len();
    // Keep whole turns, newest first, within the text budget.
    let mut kept = 0;
    let mut text = 0;
    for turn in turns.iter().rev() {
        let size = javascript_stringify(&json!(turn.messages)).len() + turn.message.len();
        if size > TURN_LIMIT {
            return Err(Invalid("turn-too-large"));
        }
        if kept > 0 && text + size > TEXT_BUDGET {
            break;
        }
        text += size;
        kept += 1;
    }
    stats.omitted_turns = turns.len() - kept;
    let mut kept: Vec<Turn> = turns.split_off(turns.len() - kept);
    // Newest attachments are most likely to matter to the next turn.
    let mut budget = ATTACHMENT_BUDGET;
    let mut users = Vec::with_capacity(kept.len());
    for turn in kept.iter().rev() {
        let mut parts = vec![json!({"type":"text","text":turn.message})];
        for attachment in &turn.attachments {
            let content_type = attachment["contentType"].as_str().unwrap_or("");
            let name = attachment["name"].as_str().unwrap_or("attachment");
            let id = attachment["id"]
                .as_str()
                .and_then(|id| Uuid::parse_str(id).ok());
            let supported = content_type.starts_with("image/") || content_type == "application/pdf";
            let reason = match id.and_then(|id| bytes.get(&id)) {
                _ if !supported => Some("unsupported type"),
                None => Some("content unavailable"),
                Some(Err(reason)) => Some(*reason),
                Some(Ok(data)) if data.len() > budget => Some("size budget"),
                Some(Ok(data)) => {
                    budget -= data.len();
                    stats.attachments_inline += 1;
                    stats.attachment_bytes += data.len();
                    parts.push(json!({"type":"file","data":{"type":"data","data":data},"mediaType":content_type,"filename":name}));
                    None
                }
            };
            if let Some(reason) = reason {
                stats.attachments_omitted += 1;
                parts.push(json!({"type":"text","text":format!("{ATTACHMENT_PREFIX} {name} ({content_type}, {} bytes). Reason: {reason}.]", attachment["sizeBytes"].as_u64().unwrap_or(0))}));
            }
        }
        users.push(parts);
    }
    users.reverse();
    let mut history = Vec::new();
    for (index, (turn, mut parts)) in kept.drain(..).zip(users).enumerate() {
        if index == 0 && stats.omitted_turns > 0 {
            parts.insert(0, json!({"type":"text","text":OMITTED_MARKER}));
        }
        let content = if parts.len() == 1 {
            parts[0]["text"].clone()
        } else {
            json!(parts)
        };
        history.push(json!({"role":"user","content":content}));
        history.extend(turn.messages);
    }
    stats.messages = history.len();
    stats.text_bytes = text;
    Ok(Materialized { history, stats })
}

fn turn(
    ledger: &Ledger,
    run: &RunRow,
    calls: &HashMap<String, Call>,
    results: &HashMap<String, Value>,
    emitted: &mut HashSet<String>,
    stats: &mut Stats,
) -> Result<Turn, Invalid> {
    let events = ledger.events.iter().filter(|e| e.run_id == run.id);
    let mut message = None;
    let mut attachments = vec![];
    let mut items = Vec::new();
    let mut deltas: HashMap<String, String> = HashMap::new();
    let mut finished: HashSet<String> = HashSet::new();
    for event in events {
        let payload = &event.payload;
        match event.kind.as_str() {
            "run.created" if event.source == "forge" => {
                if message.is_some() {
                    return Err(Invalid("duplicate-run-created"));
                }
                let text = payload["message"].as_str().filter(|t| !t.trim().is_empty());
                message = Some(text.ok_or(Invalid("run-created-message"))?.to_owned());
                if let Some(list) = payload["attachments"].as_array() {
                    attachments = list.clone();
                }
            }
            "assistant.delta" => {
                let id = payload["messageId"].as_str().unwrap_or("").to_owned();
                if !deltas.contains_key(&id) && !finished.contains(&id) {
                    items.push(Item::Pending(id.clone()));
                }
                if !finished.contains(&id) {
                    deltas
                        .entry(id)
                        .or_default()
                        .push_str(payload["delta"].as_str().unwrap_or(""));
                }
            }
            "assistant.message" => {
                let id = payload["messageId"].as_str().unwrap_or("").to_owned();
                let content = payload["content"].as_str().unwrap_or("").to_owned();
                finished.insert(id.clone());
                deltas.remove(&id);
                if let Some(position) = items
                    .iter()
                    .position(|item| matches!(item, Item::Pending(p) if *p == id))
                {
                    items[position] = Item::Text(content);
                } else {
                    items.push(Item::Text(content));
                }
            }
            kind if STARTED.contains(&kind) && !nested(payload) => {
                let id = call_id(payload).ok_or(Invalid("tool-call-without-id"))?;
                if emitted.insert(id.to_owned()) {
                    items.push(Item::Call(id.into()));
                }
            }
            kind if FINISHED.contains(&kind) && !nested(payload) => {
                if let Some(id) = call_id(payload) {
                    // A result without a prior start is still a model-visible call.
                    if emitted.insert(id.to_owned()) {
                        items.push(Item::Call(id.into()));
                    }
                    items.push(Item::Result(id.into()));
                }
            }
            _ => {}
        }
    }
    let message = message.ok_or(Invalid("run-created-missing"))?;
    let mut messages = Vec::new();
    let mut texts: Vec<String> = Vec::new();
    let mut step: Vec<String> = Vec::new();
    let mut resolved = false;
    let flush = |texts: &mut Vec<String>,
                 step: &mut Vec<String>,
                 messages: &mut Vec<Value>,
                 stats: &mut Stats|
     -> Result<(), Invalid> {
        let mut content: Vec<Value> = texts
            .drain(..)
            .filter(|t| !t.is_empty())
            .map(|t| json!({"type":"text","text":t}))
            .collect();
        let mut tool = Vec::new();
        for id in step.drain(..) {
            let call = calls.get(&id).ok_or(Invalid("tool-result-without-call"))?;
            if !tool_name(&call.name) {
                return Err(Invalid("tool-name"));
            }
            content.push(
                json!({"type":"tool-call","toolCallId":id,"toolName":call.name,"input":call.input}),
            );
            let output = match results.get(&id) {
                Some(output) => {
                    if output["type"] == "execution-denied" {
                        stats.denied_calls += 1;
                    }
                    output.clone()
                }
                None if call.name == "ask_question" => {
                    stats.unanswered_questions += 1;
                    json!({"type":"execution-denied","reason":UNANSWERED})
                }
                None => {
                    stats.unresolved_calls += 1;
                    json!({"type":"error-text","value":UNKNOWN_OUTCOME})
                }
            };
            stats.tool_calls += 1;
            tool.push(
                json!({"type":"tool-result","toolCallId":id,"toolName":call.name,"output":output}),
            );
        }
        if !content.is_empty() {
            messages.push(json!({"role":"assistant","content":content}));
        }
        if !tool.is_empty() {
            messages.push(json!({"role":"tool","content":tool}));
        }
        Ok(())
    };
    for item in items {
        match item {
            Item::Text(text) => {
                if resolved && !step.is_empty() {
                    flush(&mut texts, &mut step, &mut messages, stats)?;
                    resolved = false;
                }
                texts.push(text);
            }
            Item::Pending(id) => {
                if resolved && !step.is_empty() {
                    flush(&mut texts, &mut step, &mut messages, stats)?;
                    resolved = false;
                }
                texts.push(deltas.get(&id).cloned().unwrap_or_default());
            }
            Item::Call(id) => {
                if resolved && !step.is_empty() {
                    flush(&mut texts, &mut step, &mut messages, stats)?;
                    resolved = false;
                }
                step.push(id);
            }
            Item::Result(id) => {
                if step.contains(&id) {
                    resolved = true;
                }
            }
        }
    }
    flush(&mut texts, &mut step, &mut messages, stats)?;
    Ok(Turn {
        message,
        attachments,
        messages,
    })
}

/// Stable identity of the application input that produced an import.
pub fn fingerprint(ledger: &Ledger, history: &[Value], provider: &str, model: &str) -> String {
    let value = json!({
        "thread": ledger.thread.id,
        "eveCursor": ledger.thread.runtime_session_id,
        "headRun": ledger.runs.last().map(|r| r.id),
        "provider": provider,
        "model": model,
        "usage": ledger.usage(),
        "history": history,
    });
    format!(
        "{:x}",
        Sha256::digest(javascript_stringify(&value).as_bytes())
    )
}
