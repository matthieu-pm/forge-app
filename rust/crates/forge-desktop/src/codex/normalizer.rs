//! Codex app-server notifications as Forge agent events, ported from
//! `model-broker/adapters/codex-event-normalizer.ts`. Every string taken from
//! the runtime is bounded; raw reasoning text is never exposed.

use serde_json::{Map, Value, json};

use crate::contract::js_truncate;

#[derive(Clone, Debug, PartialEq)]
pub struct NormalizedEvent {
    pub source_event_id: String,
    pub event_type: &'static str,
    pub payload: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ServerRequest {
    Approval {
        request_id: Value,
        file_change: bool,
        thread_id: String,
        turn_id: String,
        item_id: String,
        summary: String,
        details: Value,
    },
    ToolCall {
        request_id: Value,
        thread_id: String,
        turn_id: String,
        call_id: String,
        namespace: Option<String>,
        tool: String,
        arguments: Value,
    },
}

fn bounded(value: Option<&Value>, maximum: usize) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(|text| js_truncate(text, maximum))
}

/// `typeof x === "string" ? x.slice(..) : null` and JS truthiness on the result.
fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.is_empty())
}

/// A command given as a string, or the string parts of an array joined by spaces.
fn command(value: Option<&Value>) -> Option<String> {
    bounded(value, 20_000).or_else(|| {
        value.and_then(Value::as_array).map(|parts| {
            let joined = parts
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" ");
            js_truncate(&joined, 20_000)
        })
    })
}

fn object(value: Option<&Value>) -> Option<&Map<String, Value>> {
    value.and_then(Value::as_object)
}

fn message_text(item: &Map<String, Value>) -> Option<String> {
    let direct = bounded(item.get("text"), 20_000)
        .or_else(|| bounded(item.get("message"), 20_000))
        .or_else(|| bounded(item.get("content"), 20_000));
    if let Some(direct) = non_empty(direct) {
        return Some(direct);
    }
    let parts = item.get("content")?.as_array()?;
    let joined: String = parts
        .iter()
        .map(|part| match part {
            Value::String(text) => text.clone(),
            Value::Object(part) => bounded(part.get("text"), 20_000).unwrap_or_default(),
            _ => String::new(),
        })
        .collect();
    Some(js_truncate(&joined, 100_000))
}

fn item_lifecycle_type(item_type: &str, started: bool, failed: bool) -> Option<&'static str> {
    Some(match item_type {
        "agentMessage" => return (!started).then_some("assistant.message"),
        "commandExecution" if failed => "tool.failed",
        "commandExecution" if started => "code.started",
        "commandExecution" => "code.completed",
        "fileChange" if failed => "tool.failed",
        "fileChange" if started => "file.patch.proposed",
        "fileChange" => "file.patch.applied",
        "webSearch" if failed => "tool.failed",
        "webSearch" if started => "file.search.started",
        "webSearch" => "file.search.completed",
        "mcpToolCall" | "dynamicToolCall" | "collabAgentToolCall" if failed => "tool.failed",
        "mcpToolCall" | "dynamicToolCall" | "collabAgentToolCall" if started => "tool.started",
        "mcpToolCall" | "dynamicToolCall" | "collabAgentToolCall" => "tool.completed",
        "imageView" if !started => "file.read",
        _ => return None,
    })
}

#[derive(Default)]
pub struct CodexEventNormalizer {
    sequence: u64,
}

impl CodexEventNormalizer {
    pub fn normalize(&mut self, value: &Value) -> Vec<NormalizedEvent> {
        let Some(method) = value.get("method").and_then(Value::as_str) else {
            return Vec::new();
        };
        let empty = Map::new();
        let params = match value.get("params") {
            None => &empty,
            Some(Value::Object(params)) => params,
            Some(_) => return Vec::new(),
        };
        let item = object(params.get("item"));
        let thread_id = bounded(params.get("threadId"), 255);
        let turn_id = bounded(params.get("turnId"), 255);
        let item_id = bounded(params.get("itemId"), 255)
            .or_else(|| bounded(item.and_then(|item| item.get("id")), 255))
            .unwrap_or_else(|| "unknown-item".into());
        let mut event = |event_type: &'static str, payload: Value| {
            self.sequence += 1;
            vec![NormalizedEvent {
                source_event_id: format!(
                    "{}:{}:{method}:{item_id}:{}",
                    thread_id.as_deref().unwrap_or("thread"),
                    turn_id.as_deref().unwrap_or("turn"),
                    self.sequence
                ),
                event_type,
                payload,
            }]
        };

        match method {
            "item/agentMessage/delta" => match non_empty(bounded(params.get("delta"), 100_000)) {
                Some(delta) => event(
                    "assistant.delta",
                    json!({ "messageId": item_id, "delta": delta }),
                ),
                None => Vec::new(),
            },
            "item/commandExecution/outputDelta" => {
                match non_empty(bounded(params.get("delta"), 100_000)) {
                    Some(delta) => event(
                        "code.output",
                        json!({
                            "callId": item_id,
                            "output": delta,
                            "stream": bounded(params.get("stream"), 20).unwrap_or_else(|| "stdout".into()),
                        }),
                    ),
                    None => Vec::new(),
                }
            }
            "item/reasoning/summaryTextDelta" => {
                match non_empty(bounded(params.get("delta"), 20_000)) {
                    Some(delta) => event(
                        "progress.note",
                        json!({ "messageId": item_id, "delta": delta }),
                    ),
                    None => Vec::new(),
                }
            }
            "item/reasoning/textDelta" => Vec::new(),
            "turn/plan/updated" => {
                let plan = params
                    .get("plan")
                    .and_then(Value::as_array)
                    .map(|plan| plan.iter().take(100).cloned().collect())
                    .unwrap_or_default();
                event(
                    "progress.note",
                    json!({
                        "message": bounded(params.get("explanation"), 20_000).unwrap_or_else(|| "Plan updated".into()),
                        "plan": Value::Array(plan),
                    }),
                )
            }
            "warning" | "configWarning" => {
                match non_empty(
                    bounded(params.get("message"), 20_000)
                        .or_else(|| bounded(params.get("summary"), 20_000)),
                ) {
                    Some(message) => event("progress.note", json!({ "message": message })),
                    None => Vec::new(),
                }
            }
            "error" => {
                let error = object(params.get("error")).unwrap_or(params);
                event(
                    "run.failed",
                    json!({
                        "code": bounded(error.get("codexErrorInfo"), 255).unwrap_or_else(|| "CODEX_ERROR".into()),
                        "message": bounded(error.get("message"), 2_000).unwrap_or_else(|| "The Codex runtime failed.".into()),
                    }),
                )
            }
            "turn/completed" => {
                let turn = object(params.get("turn")).unwrap_or(&empty);
                match bounded(turn.get("status"), 50).as_deref() {
                    Some("interrupted") => event("run.cancelled", json!({})),
                    Some("failed") => {
                        let error = object(turn.get("error")).unwrap_or(&empty);
                        event(
                            "run.failed",
                            json!({
                                "code": "CODEX_TURN_FAILED",
                                "message": bounded(error.get("message"), 2_000).unwrap_or_else(|| "The Codex turn failed.".into()),
                            }),
                        )
                    }
                    _ => event("run.completed", json!({})),
                }
            }
            "item/started" | "item/completed" => {
                let Some(item) = item else { return Vec::new() };
                let (Some(id), Some(kind)) = (
                    item.get("id")
                        .and_then(Value::as_str)
                        .filter(|id| !id.is_empty()),
                    item.get("type")
                        .and_then(Value::as_str)
                        .filter(|kind| !kind.is_empty()),
                ) else {
                    return Vec::new();
                };
                let status = match item.get("status") {
                    None => None,
                    Some(Value::String(status)) => Some(status.as_str()),
                    Some(_) => return Vec::new(),
                };
                let failed = matches!(status, Some("failed" | "declined" | "error"));
                let Some(event_type) = item_lifecycle_type(kind, method == "item/started", failed)
                else {
                    return Vec::new();
                };
                let mut payload = Map::new();
                payload.insert("callId".into(), json!(id));
                payload.insert("kind".into(), json!(kind));
                if let Some(status) = status {
                    payload.insert("status".into(), json!(status));
                }
                if event_type == "assistant.message" {
                    payload.insert("messageId".into(), json!(id));
                    payload.insert(
                        "content".into(),
                        json!(non_empty(message_text(item)).unwrap_or_default()),
                    );
                } else {
                    payload.insert("item".into(), Value::Object(item.clone()));
                    let query = bounded(item.get("query"), 2_000)
                        .or_else(|| bounded(item.get("pattern"), 2_000));
                    let path = bounded(item.get("path"), 2_000)
                        .or_else(|| bounded(item.get("filePath"), 2_000));
                    let tool = bounded(item.get("toolName"), 255)
                        .or_else(|| bounded(item.get("tool"), 255))
                        .or_else(|| bounded(item.get("name"), 255));
                    let title = bounded(item.get("title"), 2_000)
                        .or_else(|| bounded(item.get("summary"), 2_000));
                    for (key, value) in [
                        ("command", command(item.get("command"))),
                        ("query", query),
                        ("path", path),
                        ("toolName", tool),
                        ("title", title),
                    ] {
                        if let Some(value) = non_empty(value) {
                            payload.insert(key.into(), json!(value));
                        }
                    }
                }
                event(event_type, Value::Object(payload))
            }
            _ => Vec::new(),
        }
    }
}

/// `parseCodexServerRequest`: approvals and dynamic Forge tool calls.
pub fn parse_server_request(message: &Value) -> Option<ServerRequest> {
    let method = message.get("method")?.as_str()?;
    let request_id = message.get("id")?.clone();
    let empty = Map::new();
    let params = object(message.get("params")).unwrap_or(&empty);
    let thread_id = non_empty(bounded(params.get("threadId"), 255))?;
    let turn_id = non_empty(bounded(params.get("turnId"), 255))?;

    if method == "item/tool/call" {
        return Some(ServerRequest::ToolCall {
            request_id,
            thread_id,
            turn_id,
            call_id: non_empty(bounded(params.get("callId"), 255))?,
            tool: non_empty(bounded(params.get("tool"), 255))?,
            namespace: bounded(params.get("namespace"), 255),
            arguments: match params.get("arguments") {
                Some(Value::Object(arguments)) => Value::Object(arguments.clone()),
                Some(Value::Array(arguments)) => Value::Array(arguments.clone()),
                _ => json!({}),
            },
        });
    }
    let file_change = match method {
        "item/commandExecution/requestApproval" => false,
        "item/fileChange/requestApproval" => true,
        _ => return None,
    };
    let item_id = non_empty(bounded(params.get("itemId"), 255))?;
    let command = command(params.get("command"));
    let reason = bounded(params.get("reason"), 2_000);
    let summary = reason
        .clone()
        .or_else(|| command.clone())
        .unwrap_or_else(|| {
            if file_change {
                "Apply the proposed file changes".into()
            } else {
                "Run the proposed command".into()
            }
        });
    let mut details = Map::new();
    details.insert("command".into(), json!(command));
    details.insert("reason".into(), json!(reason));
    details.insert("cwd".into(), json!(bounded(params.get("cwd"), 2_000)));
    if let Some(decisions) = params.get("availableDecisions").and_then(Value::as_array) {
        details.insert(
            "availableDecisions".into(),
            Value::Array(decisions.iter().take(20).cloned().collect()),
        );
    }
    Some(ServerRequest::Approval {
        request_id,
        file_change,
        thread_id,
        turn_id,
        item_id,
        summary,
        details: Value::Object(details),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_streaming_assistant_output_and_the_authoritative_message() {
        let mut normalizer = CodexEventNormalizer::default();
        let delta = normalizer.normalize(&json!({
            "method": "item/agentMessage/delta",
            "params": { "threadId": "thread-1", "turnId": "turn-1", "itemId": "msg-1", "delta": "Hel" },
        }));
        assert_eq!(
            delta,
            [NormalizedEvent {
                source_event_id: "thread-1:turn-1:item/agentMessage/delta:msg-1:1".into(),
                event_type: "assistant.delta",
                payload: json!({ "messageId": "msg-1", "delta": "Hel" }),
            }]
        );
        let completed = normalizer.normalize(&json!({
            "method": "item/completed",
            "params": { "threadId": "thread-1", "turnId": "turn-1",
                "item": { "id": "msg-1", "type": "agentMessage", "content": [{ "text": "Hel" }, "lo"] } },
        }));
        assert_eq!(completed[0].event_type, "assistant.message");
        assert_eq!(
            completed[0].payload,
            json!({ "callId": "msg-1", "kind": "agentMessage", "messageId": "msg-1", "content": "Hello" })
        );
        assert!(completed[0].source_event_id.ends_with(":2"));
    }

    #[test]
    fn does_not_expose_raw_reasoning_text() {
        let mut normalizer = CodexEventNormalizer::default();
        assert!(normalizer
            .normalize(&json!({ "method": "item/reasoning/textDelta", "params": { "delta": "secret" } }))
            .is_empty());
        let summary = normalizer.normalize(&json!({
            "method": "item/reasoning/summaryTextDelta", "params": { "itemId": "r", "delta": "Checking" },
        }));
        assert_eq!(summary[0].event_type, "progress.note");
        assert_eq!(
            summary[0].source_event_id,
            "thread:turn:item/reasoning/summaryTextDelta:r:1"
        );
    }

    #[test]
    fn promotes_activity_details_and_terminal_states() {
        let mut normalizer = CodexEventNormalizer::default();
        let command = normalizer.normalize(&json!({
            "method": "item/started",
            "params": { "item": { "id": "cmd", "type": "commandExecution", "status": "inProgress", "command": ["git", "status"] } },
        }));
        assert_eq!(command[0].event_type, "code.started");
        assert_eq!(command[0].payload["command"], "git status");
        let failed = normalizer.normalize(&json!({
            "method": "item/completed",
            "params": { "item": { "id": "f", "type": "fileChange", "status": "declined", "path": "a.rs" } },
        }));
        assert_eq!(failed[0].event_type, "tool.failed");
        assert_eq!(failed[0].payload["path"], "a.rs");
        for (status, expected) in [
            ("interrupted", "run.cancelled"),
            ("failed", "run.failed"),
            ("completed", "run.completed"),
        ] {
            let events = normalizer.normalize(&json!({
                "method": "turn/completed", "params": { "turn": { "id": "t", "status": status } },
            }));
            assert_eq!(events[0].event_type, expected);
        }
        let error = normalizer
            .normalize(&json!({ "method": "error", "params": { "error": { "message": "boom" } } }));
        assert_eq!(
            error[0].payload,
            json!({ "code": "CODEX_ERROR", "message": "boom" })
        );
        assert!(
            normalizer
                .normalize(&json!({ "method": "unknown" }))
                .is_empty()
        );
        assert!(normalizer.normalize(&json!({ "params": {} })).is_empty());
    }

    #[test]
    fn parses_approval_requests_and_dynamic_tool_calls() {
        let approval = parse_server_request(&json!({
            "id": "rpc-1", "method": "item/fileChange/requestApproval",
            "params": { "threadId": "t", "turnId": "u", "itemId": "i", "cwd": "/w", "availableDecisions": ["accept"] },
        }))
        .unwrap();
        assert_eq!(
            approval,
            ServerRequest::Approval {
                request_id: json!("rpc-1"),
                file_change: true,
                thread_id: "t".into(),
                turn_id: "u".into(),
                item_id: "i".into(),
                summary: "Apply the proposed file changes".into(),
                details: json!({ "command": null, "reason": null, "cwd": "/w", "availableDecisions": ["accept"] }),
            }
        );
        let tool = parse_server_request(&json!({
            "id": 7, "method": "item/tool/call",
            "params": { "threadId": "t", "turnId": "u", "callId": "c", "namespace": "forge", "tool": "teams_list", "arguments": { "limit": 10 } },
        }))
        .unwrap();
        assert!(matches!(tool, ServerRequest::ToolCall { ref tool, .. } if tool == "teams_list"));
        assert_eq!(
            parse_server_request(
                &json!({ "id": 1, "method": "item/tool/call", "params": { "threadId": "t" } })
            ),
            None
        );
        assert_eq!(
            parse_server_request(
                &json!({ "id": 1, "method": "other", "params": { "threadId": "t", "turnId": "u" } })
            ),
            None
        );
    }
}
