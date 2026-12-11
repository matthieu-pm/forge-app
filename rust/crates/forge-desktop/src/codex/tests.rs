//! The broker, app-server adapter and process supervisor against a fake
//! `codex app-server`: a shell script that speaks the JSON-lines protocol,
//! starts a helper process like the real CLI does, and logs what it receives.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde_json::{Value, json};

use super::app_server::CodexAppServer;
use super::broker::{BrokerOptions, CodexBroker};
use super::chatgpt::{ChatGptPlan, PlanProfile, RuntimeModel};
use super::discovery::DiscoveredCli;
use super::process::ProcessOptions;
use crate::bridge::{LocalAgentSink, LocalRuntimes};
use crate::contract;

const RUN: &str = "00000000-0000-4000-8000-000000000010";
const OTHER_RUN: &str = "00000000-0000-4000-8000-000000000011";
const ATTACHMENT: &str = "00000000-0000-4000-8000-000000000020";

const SCRIPT: &str = r#"#!/bin/sh
dir='@DIR@'
echo "start $$ token=${ACCESS_TOKEN:-none} home=${CODEX_HOME:-none} args=$*" >> "$dir/log"
reply() { printf '%s\n' "$1"; }
while IFS= read -r line; do
  printf 'in %s\n' "$line" >> "$dir/log"
  mode=$(cat "$dir/mode" 2>/dev/null)
  id=$(printf '%s\n' "$line" | sed -n 's/^{"id":\([0-9][0-9]*\),"method":.*/\1/p')
  method=$(printf '%s\n' "$line" | sed -n 's/^{"id":[0-9][0-9]*,"method":"\([^"]*\)".*/\1/p')
  case "$method" in
    initialize)
      case "$mode" in
        silent) ;;
        oversized) head -c 4096 /dev/zero | tr '\000' 'x'; echo ;;
        invalid) i=0; while [ $i -lt 20 ]; do echo 'not json'; i=$((i+1)); done ;;
        *) reply "{\"id\":$id,\"result\":{}}" ;;
      esac ;;
    account/read)
      reply "{\"id\":$id,\"result\":{\"account\":{\"type\":\"chatgpt\",\"email\":\"dev@example.test\",\"planType\":\"plus\"},\"requiresOpenaiAuth\":true}}" ;;
    model/list)
      reply "{\"id\":$id,\"result\":{\"data\":[{\"id\":\"gpt-codex\",\"displayName\":\"GPT Codex\",\"supportedReasoningEfforts\":[\"low\",{\"reasoningEffort\":\"high\"}],\"contextWindow\":200000,\"hidden\":false},{\"id\":\"internal\",\"hidden\":true}],\"nextCursor\":null}}" ;;
    thread/start|thread/resume)
      reply "{\"id\":$id,\"result\":{\"thread\":{\"id\":\"thread-1\"}}}" ;;
    turn/start)
      if [ "$mode" = crash ]; then exit 3; fi
      sleep 120 </dev/null >/dev/null 2>&1 &
      echo "helper $!" >> "$dir/log"
      reply "{\"id\":$id,\"result\":{\"turn\":{\"id\":\"turn-1\",\"status\":\"inProgress\"}}}"
      reply '{"method":"item/agentMessage/delta","params":{"threadId":"thread-1","turnId":"turn-1","itemId":"msg-1","delta":"Checking"}}'
      reply '{"id":"approval-1","method":"item/commandExecution/requestApproval","params":{"threadId":"thread-1","turnId":"turn-1","itemId":"cmd-1","command":["git","status"]}}'
      reply '{"id":"tool-1","method":"item/tool/call","params":{"threadId":"thread-1","turnId":"turn-1","callId":"call-1","namespace":"forge","tool":"teams_list","arguments":{"limit":5}}}'
      reply '{"id":"unknown-1","method":"item/permissions/requestApproval","params":{"threadId":"thread-1","turnId":"turn-1"}}' ;;
    turn/interrupt)
      reply "{\"id\":$id,\"result\":{}}"
      reply '{"method":"turn/completed","params":{"threadId":"thread-1","turn":{"id":"turn-1","status":"interrupted"}}}' ;;
  esac
done
"#;

/// A fake CLI under the worktree's `target/`, removed on drop.
pub(crate) struct FakeCodex {
    directory: PathBuf,
    executable: PathBuf,
    pub(crate) user_data: PathBuf,
}

impl FakeCodex {
    pub(crate) fn new() -> Self {
        let root =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/forge-desktop-tests");
        let directory = root.join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(directory.join("user-data")).unwrap();
        let directory = std::fs::canonicalize(directory).unwrap();
        let executable = directory.join("codex");
        std::fs::write(
            &executable,
            SCRIPT.replace("@DIR@", directory.to_str().unwrap()),
        )
        .unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
        Self {
            user_data: directory.join("user-data"),
            directory,
            executable,
        }
    }

    pub(crate) fn set_mode(&self, mode: &str) {
        std::fs::write(self.directory.join("mode"), mode).unwrap();
    }

    /// Complete log lines; the script may be mid-way through writing the last.
    pub(crate) fn log(&self) -> String {
        let log = std::fs::read_to_string(self.directory.join("log")).unwrap_or_default();
        match log.rfind('\n') {
            Some(end) => log[..=end].to_string(),
            None => String::new(),
        }
    }

    pub(crate) fn lines(&self, prefix: &str) -> Vec<String> {
        self.log()
            .lines()
            .filter_map(|line| line.strip_prefix(prefix).map(str::to_string))
            .collect()
    }

    pub(crate) fn helper_pids(&self) -> Vec<i32> {
        self.lines("helper ")
            .iter()
            .map(|pid| pid.parse().unwrap())
            .collect()
    }

    pub(crate) fn requests(&self, method: &str) -> Vec<Value> {
        self.lines("in ")
            .iter()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|message| message["method"] == method)
            .collect()
    }
}

impl Drop for FakeCodex {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

pub(crate) fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

/// Waits for an asynchronous effect of the child process.
pub(crate) async fn eventually(what: &str, condition: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A broker whose discovery finds `codex` and whose ids and clock are fixed.
pub(crate) fn fake_broker(
    codex: &FakeCodex,
    options: ProcessOptions,
    now: Arc<AtomicI64>,
) -> CodexBroker {
    let executable = codex.executable.clone();
    let ids = Arc::new(AtomicU32::new(100));
    CodexBroker::new(BrokerOptions {
        discover: Arc::new(move || {
            Some(DiscoveredCli {
                executable_path: executable.clone(),
            })
        }),
        user_data: codex.user_data.clone(),
        create: Arc::new(move |executable: &Path, user_data: &Path| {
            Arc::new(CodexAppServer::new(executable, user_data, None, options))
        }),
        id: Arc::new(move || host_id(ids.fetch_add(1, Ordering::SeqCst) + 1)),
        now: Arc::new(move || now.load(Ordering::SeqCst)),
    })
}

fn host_id(sequence: u32) -> String {
    format!("00000000-0000-4000-8000-{sequence:012}")
}

struct Fixture {
    codex: FakeCodex,
    broker: CodexBroker,
    now: Arc<AtomicI64>,
}

impl Fixture {
    fn new() -> Self {
        Self::with_options(ProcessOptions::default())
    }

    fn with_options(options: ProcessOptions) -> Self {
        let codex = FakeCodex::new();
        let now = Arc::new(AtomicI64::new(1_796_947_200_000));
        let broker = fake_broker(&codex, options, Arc::clone(&now));
        Self { codex, broker, now }
    }

    async fn start(&self, run_id: &str, attachments: Value) -> (Result<Value, String>, Messages) {
        let messages = Messages::default();
        let input = contract::start_local_runtime_run(&json!({
            "runtimeId": "codex",
            "runId": run_id,
            "runtimeSessionId": null,
            "modelId": "gpt-codex",
            "reasoningEffort": "high",
            "message": "Summarize this workspace",
            "attachments": attachments,
        }))
        .unwrap();
        let result = self
            .broker
            .start_run(input, messages.sink())
            .await
            .map_err(|error| error.to_string());
        (result, messages)
    }

    async fn approve(&self, run_id: &str, approval_id: &str) -> Result<(), String> {
        let input = contract::resolve_local_runtime_approval(&json!({
            "runId": run_id,
            "approvalId": approval_id,
            "decision": "approved",
        }))
        .unwrap();
        self.broker
            .resolve_approval(input)
            .await
            .map_err(|error| error.to_string())
    }

    async fn resolve_tool(
        &self,
        run_id: &str,
        request_id: &str,
        output: Value,
    ) -> Result<(), String> {
        let input = contract::resolve_local_runtime_tool_call(&json!({
            "runId": run_id,
            "requestId": request_id,
            "success": true,
            "output": output,
        }))
        .unwrap();
        self.broker
            .resolve_tool_call(input)
            .await
            .map_err(|error| error.to_string())
    }
}

/// What the starting window receives as `local-agent-event` messages.
#[derive(Clone, Default)]
struct Messages(Arc<Mutex<Vec<Value>>>);

impl Messages {
    fn sink(&self) -> LocalAgentSink {
        let messages = Arc::clone(&self.0);
        Arc::new(move |message| messages.lock().unwrap().push(message))
    }
    fn all(&self) -> Vec<Value> {
        self.0.lock().unwrap().clone()
    }
    fn of_type(&self, event_type: &str) -> Vec<Value> {
        self.all()
            .into_iter()
            .filter(|message| {
                message["event"]["type"] == event_type || message["type"] == event_type
            })
            .collect()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lists_the_signed_in_account_and_visible_models() {
    let fixture = Fixture::new();
    let runtimes = fixture.broker.list().await.unwrap();
    assert_eq!(
        runtimes,
        [json!({
            "id": "codex",
            "label": "ChatGPT",
            "status": "ready",
            "statusReason": null,
            "accountLabel": "dev@example.test",
            "billingMode": "subscription",
            "locality": "local-only",
            "models": [{
                "selectionId": "local:codex:gpt-codex",
                "modelId": "gpt-codex",
                "displayName": "GPT Codex",
                "supportedReasoningEfforts": ["low", "high"],
                "contextWindowTokens": 200000,
            }],
        })]
    );
    // One process serves every call; it initializes once.
    fixture.broker.list().await.unwrap();
    assert_eq!(fixture.codex.lines("start ").len(), 1);
    assert_eq!(fixture.codex.requests("initialize").len(), 1);
    assert_eq!(
        fixture.codex.requests("initialize")[0]["params"]["clientInfo"]["name"],
        "forge"
    );
    fixture.broker.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn starts_approves_and_cancels_a_run_then_cleans_up_the_process_group() {
    let fixture = Fixture::new();
    let (result, messages) = fixture
        .start(
            RUN,
            json!([{
                "id": ATTACHMENT,
                "name": "notes.txt",
                "contentType": "text/plain",
                "sizeBytes": 5,
                "contentBase64": "aGVsbG8",
            }]),
        )
        .await;
    assert_eq!(
        result.unwrap(),
        json!({ "runtimeSessionId": "thread-1", "runtimeRunId": "turn-1" })
    );

    // The attachment is a read-only file in the run's private directory.
    let run_directory = fixture.codex.user_data.join("agent-runs").join(RUN);
    let attachment = run_directory.join("attachment-01-notes.txt");
    assert_eq!(std::fs::read_to_string(&attachment).unwrap(), "hello");
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&attachment), 0o400);
    assert_eq!(mode(&run_directory), 0o700);

    let turn = &fixture.codex.requests("turn/start")[0]["params"];
    assert_eq!(turn["threadId"], "thread-1");
    assert_eq!(turn["clientUserMessageId"], RUN);
    assert_eq!(turn["sandboxPolicy"], json!({ "type": "readOnly" }));
    assert_eq!(turn["approvalPolicy"], "unlessTrusted");
    assert_eq!(turn["cwd"], run_directory.to_str().unwrap());
    let text = turn["input"][0]["text"].as_str().unwrap();
    assert!(
        text.starts_with("Summarize this workspace\n\nThe user attached these read-only files.")
    );
    assert!(text.ends_with(&format!(
        "- notes.txt (text/plain): {}",
        attachment.display()
    )));
    let thread = &fixture.codex.requests("thread/start")[0]["params"];
    assert_eq!(thread["sandbox"], "readOnly");
    assert_eq!(thread["dynamicTools"][0]["name"], "forge");

    eventually("the approval and tool call", || {
        !messages.of_type("approval.requested").is_empty()
            && !messages.of_type("tool-call-request").is_empty()
    })
    .await;
    let delta = &messages.of_type("assistant.delta")[0];
    assert_eq!(delta["runId"], RUN);
    assert_eq!(delta["event"]["source"], "codex");
    assert_eq!(
        delta["event"]["payload"],
        json!({ "messageId": "msg-1", "delta": "Checking" })
    );
    assert_eq!(delta["event"]["occurredAt"], "2026-12-11T00:00:00.000Z");

    let approval = &messages.of_type("approval.requested")[0]["event"];
    assert_eq!(approval["sourceEventId"], "thread-1:turn-1:approval:cmd-1");
    let payload = &approval["payload"];
    assert_eq!(payload["risk"], "reversible-write");
    assert_eq!(payload["capabilityId"], "codex.command");
    assert_eq!(payload["summary"], "git status");
    assert_eq!(payload["expiresAt"], "2026-12-11T00:05:00.000Z");
    let approval_id = payload["approvalId"].as_str().unwrap().to_string();
    // The runtime's own request id never reaches the renderer.
    assert_ne!(approval_id, "approval-1");

    let tool = &messages.of_type("tool-call-request")[0];
    assert_eq!(tool["tool"], "teams_list");
    assert_eq!(tool["namespace"], "forge");
    assert_eq!(tool["arguments"], json!({ "limit": 5 }));
    let tool_request = tool["requestId"].as_str().unwrap().to_string();

    // Requests Forge does not handle are rejected, not left hanging.
    eventually("the rejection", || {
        fixture
            .codex
            .log()
            .contains(r#"in {"id":"unknown-1","error""#)
    })
    .await;
    assert!(
        fixture
            .codex
            .log()
            .contains("Forge cannot handle this local runtime request.")
    );

    // Approvals are run-bound and single-use: a wrong run consumes the id.
    assert_eq!(
        fixture.approve(OTHER_RUN, &approval_id).await.unwrap_err(),
        "The local runtime approval is invalid or expired."
    );
    assert_eq!(
        fixture.approve(RUN, &approval_id).await.unwrap_err(),
        "The local runtime approval is invalid or expired."
    );
    assert!(!fixture.codex.log().contains(r#"in {"id":"approval-1""#));

    fixture
        .resolve_tool(RUN, &tool_request, json!({ "teams": [] }))
        .await
        .unwrap();
    eventually("the tool result", || {
        fixture
            .codex
            .log()
            .contains(r#"in {"id":"tool-1","result""#)
    })
    .await;
    let tool_reply = fixture
        .codex
        .lines("in ")
        .into_iter()
        .find(|line| line.starts_with(r#"{"id":"tool-1""#))
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&tool_reply).unwrap()["result"],
        json!({ "contentItems": [{ "type": "inputText", "text": "{\"teams\":[]}" }], "success": true })
    );
    assert_eq!(
        fixture
            .resolve_tool(RUN, &tool_request, json!("again"))
            .await
            .unwrap_err(),
        "The local runtime tool call is invalid or expired."
    );

    fixture.broker.cancel(RUN.into()).await.unwrap();
    assert_eq!(
        fixture.codex.requests("turn/interrupt")[0]["params"],
        json!({ "threadId": "thread-1", "turnId": "turn-1" })
    );
    eventually("the cancellation", || {
        !messages.of_type("run.cancelled").is_empty()
    })
    .await;
    assert_eq!(fixture.broker.active_runs(), 0);

    // Quitting stops the whole process group, including the CLI's helpers.
    let pid = fixture.broker.runtime_pid().unwrap();
    let helper = fixture.codex.helper_pids()[0];
    assert!(alive(pid) && alive(helper));
    fixture.broker.stop();
    assert_eq!(fixture.broker.runtime_pid(), None);
    eventually("the helper to exit", || !alive(helper)).await;
    eventually("the runtime to exit", || !alive(pid)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn approves_once_within_the_expiry() {
    let fixture = Fixture::new();
    let (result, messages) = fixture.start(RUN, json!([])).await;
    result.unwrap();
    eventually("the approval", || {
        !messages.of_type("approval.requested").is_empty()
    })
    .await;
    let approval_id = messages.of_type("approval.requested")[0]["event"]["payload"]["approvalId"]
        .as_str()
        .unwrap()
        .to_string();

    fixture.approve(RUN, &approval_id).await.unwrap();
    eventually("the decision", || {
        fixture.codex.log().contains(r#"in {"id":"approval-1""#)
    })
    .await;
    assert!(
        fixture
            .codex
            .log()
            .contains(r#"in {"id":"approval-1","result":{"decision":"accept"}}"#)
    );
    let resolved = &messages.of_type("approval.resolved")[0]["event"];
    assert_eq!(
        resolved["sourceEventId"],
        format!("{RUN}:approval:{approval_id}:resolved")
    );
    assert_eq!(
        resolved["payload"],
        json!({ "approvalId": approval_id, "decision": "approved" })
    );
    assert_eq!(
        fixture.approve(RUN, &approval_id).await.unwrap_err(),
        "The local runtime approval is invalid or expired."
    );

    // Pending tool calls expire after a minute.
    let tool_request = messages.of_type("tool-call-request")[0]["requestId"]
        .as_str()
        .unwrap()
        .to_string();
    fixture.now.fetch_add(60_000, Ordering::SeqCst);
    assert_eq!(
        fixture
            .resolve_tool(RUN, &tool_request, json!("late"))
            .await
            .unwrap_err(),
        "The local runtime tool call is invalid or expired."
    );
    fixture.broker.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn answers_abandoned_tool_calls_when_a_run_ends() {
    let fixture = Fixture::new();
    let (result, messages) = fixture.start(RUN, json!([])).await;
    result.unwrap();
    eventually("the tool call", || {
        !messages.of_type("tool-call-request").is_empty()
    })
    .await;
    fixture.broker.cancel(RUN.into()).await.unwrap();
    eventually("the abandoned tool reply", || {
        fixture
            .codex
            .log()
            .contains(r#"in {"id":"tool-1","result""#)
    })
    .await;
    assert!(
        fixture
            .codex
            .log()
            .contains("The Forge run ended before the tool call completed.")
    );
    fixture.broker.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rejects_attachments_whose_content_does_not_match_their_size() {
    let fixture = Fixture::new();
    let (result, _) = fixture
        .start(
            RUN,
            json!([{
                "id": ATTACHMENT,
                "name": "notes.txt",
                "contentType": "text/plain",
                "sizeBytes": 6,
                "contentBase64": "aGVsbG8=",
            }]),
        )
        .await;
    assert_eq!(
        result.unwrap_err(),
        "A local runtime attachment failed validation."
    );
    assert!(fixture.codex.requests("turn/start").is_empty());
    assert_eq!(fixture.broker.active_runs(), 0);
    fixture.broker.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restarts_and_reinitializes_after_the_runtime_crashes() {
    let fixture = Fixture::new();
    fixture.codex.set_mode("crash");
    let (result, _) = fixture.start(RUN, json!([])).await;
    assert_eq!(result.unwrap_err(), "The local runtime exited (3).");
    assert_eq!(fixture.broker.active_runs(), 0);
    eventually("the crashed process to be forgotten", || {
        fixture.broker.runtime_pid().is_none()
    })
    .await;

    fixture.codex.set_mode("");
    let (result, _) = fixture.start(OTHER_RUN, json!([])).await;
    result.unwrap();
    assert_eq!(fixture.codex.lines("start ").len(), 2);
    assert_eq!(fixture.codex.requests("initialize").len(), 2);
    fixture.broker.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stops_a_runtime_that_breaks_the_protocol() {
    let limited = ProcessOptions {
        max_line_bytes: 1024,
        ..ProcessOptions::default()
    };
    // Only the unanswered request needs a short deadline; the others keep 15 s.
    let impatient = ProcessOptions {
        request_timeout: Duration::from_millis(500),
        ..ProcessOptions::default()
    };
    for (mode, options, expected) in [
        (
            "oversized",
            limited,
            "The local runtime emitted an oversized message.",
        ),
        (
            "invalid",
            limited,
            "The local runtime emitted too many invalid messages.",
        ),
        (
            "silent",
            impatient,
            "The local runtime did not respond in time.",
        ),
    ] {
        let codex = FakeCodex::new();
        codex.set_mode(mode);
        let server = CodexAppServer::new(&codex.executable, &codex.user_data, None, options);
        assert_eq!(server.initialize().await.unwrap_err(), expected, "{mode}");
        if mode != "silent" {
            eventually("the runtime to stop", || server.process().pid().is_none()).await;
        }
        server.stop_blocking();
    }
    // The broker reports a broken runtime as needing repair.
    let fixture = Fixture::new();
    fixture.codex.set_mode("invalid");
    let runtimes = fixture.broker.list().await.unwrap();
    assert_eq!(runtimes[0]["status"], "repair-required");
    assert_eq!(fixture.broker.runtime_pid(), None);
}

/// A connected ChatGPT plan whose token the test can rotate.
struct FakePlan(Mutex<String>);

#[async_trait]
impl ChatGptPlan for FakePlan {
    async fn profile(&self) -> Result<Option<PlanProfile>, String> {
        Ok(Some(PlanProfile {
            email: Some("plan@example.test".into()),
            plan_enabled: true,
        }))
    }
    async fn models(&self) -> Result<Vec<RuntimeModel>, String> {
        Ok(vec![RuntimeModel {
            id: "gpt-plan".into(),
            display_name: "GPT Plan".into(),
            supported_reasoning_efforts: vec!["medium".into()],
            context_window_tokens: None,
        }])
    }
    async fn access_token(&self) -> Result<String, String> {
        Ok(self.0.lock().unwrap().clone())
    }
    async fn login(&self) -> Result<Value, String> {
        Ok(json!({ "type": "chatgpt", "connected": true }))
    }
    fn cancel_login(&self) {}
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn runs_on_the_plan_token_and_restarts_when_it_changes() {
    let codex = FakeCodex::new();
    let plan = Arc::new(FakePlan(Mutex::new("token-1".into())));
    let server = CodexAppServer::new(
        &codex.executable,
        &codex.user_data,
        Some(plan.clone() as Arc<dyn ChatGptPlan>),
        ProcessOptions::default(),
    );
    let snapshot = server.snapshot().await.unwrap();
    assert_eq!(
        snapshot.account.unwrap().plan_type.as_deref(),
        Some("ChatGPT plan")
    );
    // The plan snapshot needs no process.
    assert!(codex.lines("start ").is_empty());

    server
        .start_thread("gpt-plan", &codex.user_data)
        .await
        .unwrap();
    let home = codex.user_data.join("chatgpt-codex");
    let starts = codex.lines("start ");
    assert_eq!(starts.len(), 1);
    assert!(starts[0].contains(&format!("token=token-1 home={}", home.display())));
    assert!(starts[0].contains(r#"model_provider="openai_chatgpt_plan""#));
    assert!(starts[0].contains("disable_response_storage=true"));
    assert_eq!(
        std::fs::metadata(&home).unwrap().permissions().mode() & 0o777,
        0o700
    );
    let first = server.process().pid().unwrap();

    server
        .start_thread("gpt-plan", &codex.user_data)
        .await
        .unwrap();
    assert_eq!(codex.lines("start ").len(), 1);

    *plan.0.lock().unwrap() = "token-2".into();
    server
        .start_thread("gpt-plan", &codex.user_data)
        .await
        .unwrap();
    let starts = codex.lines("start ");
    assert_eq!(starts.len(), 2);
    assert!(starts[1].contains("token=token-2"));
    assert_eq!(codex.requests("initialize").len(), 2);
    assert_eq!(
        codex.requests("initialize")[1]["params"]["clientInfo"]["name"],
        "Forge"
    );
    eventually("the replaced runtime to exit", || !alive(first)).await;
    server.stop_blocking();
}
