//! The local model broker, ported from `model-broker/broker.ts`.
//!
//! One Codex app-server serves every run. Its notifications and requests are
//! bound to a run by turn or thread id and delivered only to the window that
//! started the run. Approvals and tool calls get host-issued ids, belong to
//! exactly one run, expire, and are consumed once.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

use async_trait::async_trait;
use base64::Engine;
use base64::engine::DecodePaddingMode;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};
use chrono::{SecondsFormat, TimeZone, Utc};
use serde_json::{Value, json};

use super::app_server::CodexAppServer;
use super::discovery::DiscoveredCli;
use super::normalizer::{
    CodexEventNormalizer, NormalizedEvent, ServerRequest, parse_server_request,
};
use super::process::Unsubscribe;
use crate::bridge::{BridgeError, LocalAgentSink, LocalRuntimes};
use crate::contract::{
    ResolveLocalRuntimeApproval, ResolveLocalRuntimeToolCall, StartLocalRuntimeRun,
};

const APPROVAL_TTL_MS: i64 = 5 * 60_000;
const TOOL_CALL_TTL_MS: i64 = 60_000;

pub type Discover = Arc<dyn Fn() -> Option<DiscoveredCli> + Send + Sync>;
/// Creates the app-server for an executable and the user data directory.
pub type CreateCodex = Arc<dyn Fn(&Path, &Path) -> Arc<CodexAppServer> + Send + Sync>;
pub type IdSource = Arc<dyn Fn() -> String + Send + Sync>;
pub type Millis = Arc<dyn Fn() -> i64 + Send + Sync>;

pub struct BrokerOptions {
    pub discover: Discover,
    pub user_data: PathBuf,
    pub create: CreateCodex,
    pub id: IdSource,
    pub now: Millis,
}

struct ActiveRun {
    thread_id: String,
    turn_id: Option<String>,
    normalizer: CodexEventNormalizer,
    sink: LocalAgentSink,
}

struct PendingApproval {
    run_id: String,
    request_id: Value,
    expires_at: i64,
}

struct PendingToolCall {
    run_id: String,
    request_id: Value,
    call_id: String,
    tool: String,
    expires_at: i64,
}

#[derive(Default)]
struct State {
    runs: HashMap<String, ActiveRun>,
    by_thread: HashMap<String, String>,
    by_turn: HashMap<String, String>,
    approvals: HashMap<String, PendingApproval>,
    tool_calls: HashMap<String, PendingToolCall>,
}

struct Shared {
    options: BrokerOptions,
    codex: Mutex<Option<Arc<CodexAppServer>>>,
    subscriptions: Mutex<Vec<Unsubscribe>>,
    state: Mutex<State>,
}

pub struct CodexBroker(Arc<Shared>);

fn native(message: String) -> BridgeError {
    BridgeError::Native(message)
}

impl Shared {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("broker state lock")
    }

    fn current_codex(&self) -> Option<Arc<CodexAppServer>> {
        self.codex.lock().expect("codex lock").clone()
    }

    fn occurred_at(&self) -> String {
        Utc.timestamp_millis_opt((self.options.now)())
            .single()
            .unwrap_or_default()
            .to_rfc3339_opts(SecondsFormat::Millis, true)
    }

    fn runtime_event(
        &self,
        run_id: &str,
        source_event_id: String,
        event_type: &str,
        payload: Value,
    ) -> Value {
        json!({
            "type": "runtime-event",
            "runId": run_id,
            "event": {
                "sourceEventId": source_event_id,
                "type": event_type,
                "payload": payload,
                "source": "codex",
                "occurredAt": self.occurred_at(),
            },
        })
    }

    fn run_for_message(state: &State, message: &Value) -> Option<String> {
        let params = message.get("params").filter(|params| params.is_object());
        let text = |value: Option<&Value>| {
            value
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
        };
        // A string `turnId` wins even when empty; only then is `turn.id` consulted.
        let turn_id = params.and_then(|params| match params.get("turnId") {
            Some(id @ Value::String(_)) => text(Some(id)),
            _ => text(params.get("turn").and_then(|turn| turn.get("id"))),
        });
        let thread_id = text(params.and_then(|params| params.get("threadId")));
        let run_id = turn_id
            .and_then(|turn| state.by_turn.get(&turn).cloned())
            .or_else(|| thread_id.and_then(|thread| state.by_thread.get(&thread).cloned()))?;
        state.runs.contains_key(&run_id).then_some(run_id)
    }

    fn handle_notification(self: &Arc<Self>, message: &Value) {
        let (run_id, events, sink) = {
            let mut state = self.state();
            let Some(run_id) = Self::run_for_message(&state, message) else {
                return;
            };
            let run = state.runs.get_mut(&run_id).expect("run exists");
            (
                run_id,
                run.normalizer.normalize(message),
                Arc::clone(&run.sink),
            )
        };
        for NormalizedEvent {
            source_event_id,
            event_type,
            payload,
        } in events
        {
            sink(self.runtime_event(&run_id, source_event_id, event_type, payload));
            if matches!(event_type, "run.completed" | "run.cancelled" | "run.failed") {
                self.finish_run(&run_id);
            }
        }
    }

    fn handle_request(self: &Arc<Self>, message: &Value) {
        let request = parse_server_request(message);
        let run = {
            let state = self.state();
            Self::run_for_message(&state, message).and_then(|run_id| {
                state
                    .runs
                    .get(&run_id)
                    .map(|run| (run_id, Arc::clone(&run.sink)))
            })
        };
        let (Some((run_id, sink)), Some(request)) = (run, request) else {
            if let (Some(codex), Some(id)) = (self.current_codex(), message.get("id")) {
                codex.reject(
                    id,
                    -32_601,
                    "Forge cannot handle this local runtime request.",
                );
            }
            return;
        };
        let now = (self.options.now)();
        match request {
            ServerRequest::ToolCall {
                request_id,
                thread_id,
                turn_id,
                call_id,
                namespace,
                tool,
                arguments,
            } => {
                let id = (self.options.id)();
                self.state().tool_calls.insert(
                    id.clone(),
                    PendingToolCall {
                        run_id: run_id.clone(),
                        request_id,
                        call_id: call_id.clone(),
                        tool: tool.clone(),
                        expires_at: now + TOOL_CALL_TTL_MS,
                    },
                );
                sink(self.runtime_event(
                    &run_id,
                    format!("{thread_id}:{turn_id}:tool:{call_id}:started"),
                    "tool.started",
                    json!({
                        "callId": call_id,
                        "toolName": tool,
                        "namespace": namespace,
                        "input": arguments,
                    }),
                ));
                sink(json!({
                    "type": "tool-call-request",
                    "runId": run_id,
                    "requestId": id,
                    "namespace": namespace,
                    "tool": tool,
                    "arguments": arguments,
                }));
            }
            ServerRequest::Approval {
                request_id,
                file_change,
                thread_id,
                turn_id,
                item_id,
                summary,
                details,
            } => {
                let id = (self.options.id)();
                self.state().approvals.insert(
                    id.clone(),
                    PendingApproval {
                        run_id: run_id.clone(),
                        request_id,
                        expires_at: now + APPROVAL_TTL_MS,
                    },
                );
                let expires_at = Utc
                    .timestamp_millis_opt(now + APPROVAL_TTL_MS)
                    .single()
                    .unwrap_or_default()
                    .to_rfc3339_opts(SecondsFormat::Millis, true);
                sink(self.runtime_event(
                    &run_id,
                    format!("{thread_id}:{turn_id}:approval:{item_id}"),
                    "approval.requested",
                    json!({
                        "approvalId": id,
                        "risk": if file_change { "important-write" } else { "reversible-write" },
                        "capabilityId": if file_change { "codex.file-change" } else { "codex.command" },
                        "summary": summary,
                        "details": details,
                        "expiresAt": expires_at,
                    }),
                ));
            }
        }
    }

    /// Forgets the run, its approvals and its tool calls; outstanding tool
    /// calls are answered as failed so the runtime does not wait on them.
    fn finish_run(&self, run_id: &str) {
        let abandoned: Vec<Value> = {
            let mut state = self.state();
            let Some(run) = state.runs.remove(run_id) else {
                return;
            };
            state.by_thread.remove(&run.thread_id);
            if let Some(turn) = &run.turn_id {
                state.by_turn.remove(turn);
            }
            state
                .approvals
                .retain(|_, pending| pending.run_id != run_id);
            let mut abandoned = Vec::new();
            state.tool_calls.retain(|_, pending| {
                let keep = pending.run_id != run_id;
                if !keep {
                    abandoned.push(pending.request_id.clone());
                }
                keep
            });
            abandoned
        };
        if let Some(codex) = self.current_codex() {
            for request_id in abandoned {
                codex.respond(
                    &request_id,
                    json!({
                        "contentItems": [{
                            "type": "inputText",
                            "text": "The Forge run ended before the tool call completed.",
                        }],
                        "success": false,
                    }),
                );
            }
        }
    }

    fn reset_codex(&self, blocking: bool) {
        for unsubscribe in self
            .subscriptions
            .lock()
            .expect("subscriptions lock")
            .drain(..)
        {
            unsubscribe();
        }
        if let Some(codex) = self.codex.lock().expect("codex lock").take() {
            if blocking {
                codex.stop_blocking();
            } else {
                codex.stop();
            }
        }
    }

    fn ensure_codex(self: &Arc<Self>, discovered: &DiscoveredCli) -> Arc<CodexAppServer> {
        let codex = {
            let mut slot = self.codex.lock().expect("codex lock");
            Arc::clone(slot.get_or_insert_with(|| {
                (self.options.create)(&discovered.executable_path, &self.options.user_data)
            }))
        };
        let mut subscriptions = self.subscriptions.lock().expect("subscriptions lock");
        if subscriptions.is_empty() {
            let weak: Weak<Shared> = Arc::downgrade(self);
            subscriptions.push(codex.subscribe(Arc::new(move |message| {
                if let Some(shared) = weak.upgrade() {
                    shared.handle_notification(message);
                }
            })));
            let weak: Weak<Shared> = Arc::downgrade(self);
            subscriptions.push(codex.subscribe_requests(Arc::new(move |message| {
                if let Some(shared) = weak.upgrade() {
                    shared.handle_request(message);
                }
            })));
        }
        codex
    }
}

fn snapshot(
    status: &str,
    reason: Option<&str>,
    account: Option<String>,
    models: Vec<Value>,
) -> Value {
    json!({
        "id": "codex",
        "label": "ChatGPT",
        "status": status,
        "statusReason": reason,
        "accountLabel": account,
        "billingMode": "subscription",
        "locality": "local-only",
        "models": models,
    })
}

/// Node's `Buffer.from(value, "base64")` tolerates missing padding.
const LENIENT_BASE64: GeneralPurpose = GeneralPurpose::new(
    &base64::alphabet::STANDARD,
    GeneralPurposeConfig::new()
        .with_decode_padding_mode(DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true),
);

impl CodexBroker {
    pub fn new(options: BrokerOptions) -> Self {
        Self(Arc::new(Shared {
            options,
            codex: Mutex::new(None),
            subscriptions: Mutex::new(Vec::new()),
            state: Mutex::new(State::default()),
        }))
    }

    /// The running app-server's process id, for supervision checks.
    pub fn runtime_pid(&self) -> Option<i32> {
        self.0
            .current_codex()
            .and_then(|codex| codex.process().pid())
    }

    pub fn active_runs(&self) -> usize {
        self.0.state().runs.len()
    }

    pub async fn inspect(&self) -> Value {
        let Some(discovered) = (self.0.options.discover)() else {
            return snapshot(
                "unavailable",
                Some("Codex CLI was not found in a trusted location."),
                None,
                Vec::new(),
            );
        };
        let codex = self.0.ensure_codex(&discovered);
        match codex.snapshot().await {
            Ok(snapshot_value) => match snapshot_value.account {
                None => snapshot(
                    "login-required",
                    Some("Continue with ChatGPT to connect your plan."),
                    None,
                    Vec::new(),
                ),
                Some(account) => snapshot(
                    "ready",
                    None,
                    Some(
                        account
                            .email
                            .or(account.plan_type)
                            .unwrap_or_else(|| "ChatGPT".into()),
                    ),
                    snapshot_value
                        .models
                        .into_iter()
                        .map(|model| {
                            json!({
                                "selectionId": format!("local:codex:{}", model.id),
                                "modelId": model.id,
                                "displayName": model.display_name,
                                "supportedReasoningEfforts": model.supported_reasoning_efforts,
                                "contextWindowTokens": model.context_window_tokens,
                            })
                        })
                        .collect(),
                ),
            },
            Err(_) => {
                self.0.reset_codex(false);
                snapshot(
                    "repair-required",
                    Some(
                        "ChatGPT could not connect. Sign in again, or update the Codex CLI and retry.",
                    ),
                    None,
                    Vec::new(),
                )
            }
        }
    }

    async fn materialize_message(
        input: &StartLocalRuntimeRun,
        cwd: &Path,
    ) -> Result<String, BridgeError> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut lines = Vec::new();
        for (index, attachment) in input.attachments.iter().enumerate() {
            let path = cwd.join(format!("attachment-{:02}-{}", index + 1, attachment.name));
            let content = LENIENT_BASE64
                .decode(attachment.content_base64.as_bytes())
                .unwrap_or_default();
            if content.len() as u64 != attachment.size_bytes {
                return Err(BridgeError::Invalid(
                    "A local runtime attachment failed validation.".into(),
                ));
            }
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o400)
                .open(&path)
                .and_then(|mut file| file.write_all(&content))
                .map_err(BridgeError::native)?;
            lines.push(format!(
                "- {} ({}): {}",
                attachment.name,
                attachment.content_type,
                path.display()
            ));
        }
        Ok(if lines.is_empty() {
            input.message.clone()
        } else {
            format!(
                "{}\n\nThe user attached these read-only files. Read them only when relevant:\n{}",
                input.message,
                lines.join("\n")
            )
        })
    }
}

#[async_trait]
impl LocalRuntimes for CodexBroker {
    fn supported(&self) -> bool {
        true
    }

    async fn list(&self) -> Result<Vec<Value>, BridgeError> {
        Ok(vec![self.inspect().await])
    }

    async fn start_login(&self, _runtime_id: &'static str) -> Result<Value, BridgeError> {
        if !self.0.state().runs.is_empty() {
            return Err(BridgeError::Invalid(
                "Wait for your current ChatGPT runs to finish before signing in again.".into(),
            ));
        }
        let discovered = (self.0.options.discover)()
            .ok_or_else(|| BridgeError::Unavailable("Codex CLI is not installed.".into()))?;
        self.0
            .ensure_codex(&discovered)
            .start_chatgpt_login()
            .await
            .map_err(native)
    }

    async fn start_run(
        &self,
        input: StartLocalRuntimeRun,
        sink: LocalAgentSink,
    ) -> Result<Value, BridgeError> {
        let discovered = (self.0.options.discover)()
            .ok_or_else(|| BridgeError::Unavailable("Codex CLI is not installed.".into()))?;
        let codex = self.0.ensure_codex(&discovered);
        let cwd = self
            .0
            .options
            .user_data
            .join("agent-runs")
            .join(&input.run_id);
        {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&cwd)
                .map_err(BridgeError::native)?;
        }
        let message = Self::materialize_message(&input, &cwd).await?;
        let thread_id = match &input.runtime_session_id {
            Some(session) => codex.resume_thread(session, &input.model_id).await,
            None => codex.start_thread(&input.model_id, &cwd).await,
        }
        .map_err(native)?;
        {
            let mut state = self.0.state();
            state.runs.insert(
                input.run_id.clone(),
                ActiveRun {
                    thread_id: thread_id.clone(),
                    turn_id: None,
                    normalizer: CodexEventNormalizer::default(),
                    sink,
                },
            );
            state
                .by_thread
                .insert(thread_id.clone(), input.run_id.clone());
        }
        match codex
            .start_turn(
                &thread_id,
                &message,
                &input.model_id,
                &input.reasoning_effort,
                &cwd,
                &input.run_id,
            )
            .await
        {
            Ok(turn_id) => {
                let mut state = self.0.state();
                if let Some(run) = state.runs.get_mut(&input.run_id) {
                    run.turn_id = Some(turn_id.clone());
                }
                state.by_turn.insert(turn_id.clone(), input.run_id.clone());
                Ok(json!({ "runtimeSessionId": thread_id, "runtimeRunId": turn_id }))
            }
            Err(error) => {
                self.0.finish_run(&input.run_id);
                Err(native(error))
            }
        }
    }

    async fn cancel(&self, run_id: String) -> Result<(), BridgeError> {
        let target = {
            let state = self.0.state();
            state.runs.get(&run_id).and_then(|run| {
                run.turn_id
                    .clone()
                    .map(|turn| (run.thread_id.clone(), turn))
            })
        };
        let (Some((thread, turn)), Some(codex)) = (target, self.0.current_codex()) else {
            return Ok(());
        };
        codex.interrupt_turn(&thread, &turn).await.map_err(native)
    }

    async fn resolve_approval(
        &self,
        input: ResolveLocalRuntimeApproval,
    ) -> Result<(), BridgeError> {
        let now = (self.0.options.now)();
        let pending = self.0.state().approvals.remove(&input.approval_id);
        let Some(pending) =
            pending.filter(|pending| pending.run_id == input.run_id && pending.expires_at > now)
        else {
            return Err(BridgeError::Invalid(
                "The local runtime approval is invalid or expired.".into(),
            ));
        };
        if let Some(codex) = self.0.current_codex() {
            codex.respond(
                &pending.request_id,
                json!({ "decision": if input.decision == "approved" { "accept" } else { "decline" } }),
            );
        }
        let sink = self
            .0
            .state()
            .runs
            .get(&input.run_id)
            .map(|run| Arc::clone(&run.sink));
        if let Some(sink) = sink {
            sink(self.0.runtime_event(
                &input.run_id,
                format!("{}:approval:{}:resolved", input.run_id, input.approval_id),
                "approval.resolved",
                json!({ "approvalId": input.approval_id, "decision": input.decision }),
            ));
        }
        Ok(())
    }

    async fn resolve_tool_call(
        &self,
        input: ResolveLocalRuntimeToolCall,
    ) -> Result<(), BridgeError> {
        let now = (self.0.options.now)();
        let pending = self.0.state().tool_calls.remove(&input.request_id);
        let Some(pending) =
            pending.filter(|pending| pending.run_id == input.run_id && pending.expires_at > now)
        else {
            return Err(BridgeError::Invalid(
                "The local runtime tool call is invalid or expired.".into(),
            ));
        };
        // `JSON.stringify(undefined)` is `undefined`, which drops the field.
        let text = match &input.output {
            Some(Value::String(text)) => Some(text.clone()),
            Some(output) => Some(output.to_string()),
            None => None,
        };
        let mut item = serde_json::Map::new();
        item.insert("type".into(), json!("inputText"));
        if let Some(text) = text {
            item.insert("text".into(), json!(text));
        }
        if let Some(codex) = self.0.current_codex() {
            codex.respond(
                &pending.request_id,
                json!({ "contentItems": [Value::Object(item)], "success": input.success }),
            );
        }
        let sink = self
            .0
            .state()
            .runs
            .get(&input.run_id)
            .map(|run| Arc::clone(&run.sink));
        if let Some(sink) = sink {
            let mut payload = serde_json::Map::new();
            payload.insert("callId".into(), json!(pending.call_id));
            payload.insert("toolName".into(), json!(pending.tool));
            payload.insert(
                "status".into(),
                json!(if input.success { "completed" } else { "failed" }),
            );
            if let Some(output) = input.output {
                payload.insert("output".into(), output);
            }
            sink(self.0.runtime_event(
                &input.run_id,
                format!("{}:tool:{}:resolved", input.run_id, pending.call_id),
                if input.success {
                    "tool.completed"
                } else {
                    "tool.failed"
                },
                Value::Object(payload),
            ));
        }
        Ok(())
    }

    fn stop(&self) {
        self.0.reset_codex(true);
        let mut state = self.0.state();
        *state = State::default();
    }
}
