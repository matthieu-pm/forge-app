//! Drives every bridge command through Tauri's IPC entry point with the mock
//! runtime and the app's generated ACL, so origin scoping is tested as shipped.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder};
use tauri::webview::InvokeRequest;
use tauri::{App, Listener, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::bridge::{
    Bridge, BridgeError, LocalAgentSink, LocalRuntimes, NativeEffects, NoUpdates, UnavailableAuth,
    UnavailableLocalRuntimes,
};
use crate::command_names::COMMANDS;
use crate::contract::{
    Notification, ResolveLocalRuntimeApproval, ResolveLocalRuntimeToolCall, StartLocalRuntimeRun,
    ThemeSource,
};
use crate::events::HOST_EVENT;
use crate::window_state::WindowStateStore;
use crate::windows::{WindowEnvironment, WindowManager};
use crate::{PendingRoutes, application_capability, forge_command_handler, handle_deep_link};

const ORIGIN: &str = "https://forge.example";
const RUN: &str = "00000000-0000-4000-8000-000000000010";
const OTHER: &str = "00000000-0000-4000-8000-000000000099";

#[derive(Default)]
struct RecordingEffects {
    calls: Mutex<Vec<String>>,
}

impl RecordingEffects {
    fn push(&self, call: String) -> Result<(), BridgeError> {
        self.calls.lock().unwrap().push(call);
        Ok(())
    }
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl NativeEffects for RecordingEffects {
    fn copy_text(&self, text: &str) -> Result<(), BridgeError> {
        self.push(format!("copy {text}"))
    }
    fn open_external(&self, url: &str) -> Result<(), BridgeError> {
        self.push(format!("external {url}"))
    }
    fn set_unread_count(&self, count: i64) -> Result<(), BridgeError> {
        self.push(format!("badge {count}"))
    }
    fn set_theme_source(&self, source: ThemeSource) -> Result<(), BridgeError> {
        self.push(format!("theme {source:?}"))
    }
    fn show_notification(&self, notification: Notification) -> Result<(), BridgeError> {
        self.push(format!(
            "notify {}",
            serde_json::to_string(&notification).unwrap()
        ))
    }
}

/// Emits one event through the sink, as the 4d Codex broker will.
struct EchoRuntimes;

#[async_trait]
impl LocalRuntimes for EchoRuntimes {
    fn supported(&self) -> bool {
        true
    }
    async fn list(&self) -> Result<Vec<Value>, BridgeError> {
        Ok(vec![json!({ "id": "codex" })])
    }
    async fn start_login(&self, runtime_id: &'static str) -> Result<Value, BridgeError> {
        Ok(json!({ "runtimeId": runtime_id }))
    }
    async fn start_run(
        &self,
        input: StartLocalRuntimeRun,
        sink: LocalAgentSink,
    ) -> Result<Value, BridgeError> {
        sink(json!({ "type": "runtime-event", "runId": input.run_id }));
        Ok(json!({ "runtimeSessionId": "session-1", "runtimeRunId": "run-1" }))
    }
    async fn cancel(&self, _: String) -> Result<(), BridgeError> {
        Ok(())
    }
    async fn resolve_approval(&self, _: ResolveLocalRuntimeApproval) -> Result<(), BridgeError> {
        Ok(())
    }
    async fn resolve_tool_call(&self, _: ResolveLocalRuntimeToolCall) -> Result<(), BridgeError> {
        Ok(())
    }
    fn stop(&self) {}
}

struct Harness {
    app: App<MockRuntime>,
    windows: Arc<WindowManager<MockRuntime>>,
    effects: Arc<RecordingEffects>,
    opened: Arc<Mutex<Vec<String>>>,
    directory: std::path::PathBuf,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

fn harness_with(runtimes: Arc<dyn LocalRuntimes>) -> Harness {
    let app = mock_builder()
        .manage(PendingRoutes::default())
        .invoke_handler(forge_command_handler!())
        .build(tauri::generate_context!(test = true))
        .expect("mock app builds");
    app.add_capability(application_capability(ORIGIN))
        .expect("capability resolves against the generated ACL");
    let directory =
        std::env::temp_dir().join(format!("forge-desktop-ipc-{}", uuid::Uuid::new_v4()));
    let opened = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&opened);
    let windows = WindowManager::new(
        app.handle().clone(),
        ORIGIN.into(),
        false,
        WindowStateStore::new(&directory),
        WindowEnvironment {
            open_external: Arc::new(move |url: &str| sink.lock().unwrap().push(url.to_string())),
            work_areas: Arc::new(Vec::new),
            // Vibrancy needs a real NSWindow; the mock runtime has none.
            vibrancy: false,
        },
    );
    let effects = Arc::new(RecordingEffects::default());
    app.manage(Bridge {
        app_origin: ORIGIN.into(),
        host_version: "0.1.0".into(),
        effects: effects.clone(),
        windows: windows.clone(),
        auth: Arc::new(UnavailableAuth),
        runtimes,
        updates: Arc::new(NoUpdates),
    });
    Harness {
        app,
        windows,
        effects,
        opened,
        directory,
    }
}

fn harness() -> Harness {
    harness_with(Arc::new(UnavailableLocalRuntimes))
}

fn invoke_from(
    window: &WebviewWindow<MockRuntime>,
    origin: &str,
    command: &str,
    body: Value,
) -> Result<Value, Value> {
    get_ipc_response(
        window,
        InvokeRequest {
            cmd: command.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: origin.parse().unwrap(),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.into(),
        },
    )
    .map(|response| response.deserialize::<Value>().unwrap())
}

fn invoke(window: &WebviewWindow<MockRuntime>, command: &str, body: Value) -> Result<Value, Value> {
    invoke_from(window, ORIGIN, command, body)
}

fn error_text(result: Result<Value, Value>) -> String {
    match result.expect_err("command must fail") {
        Value::String(message) => message,
        other => other.to_string(),
    }
}

fn record_events(window: &WebviewWindow<MockRuntime>) -> Arc<Mutex<Vec<Value>>> {
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&events);
    window.listen(HOST_EVENT, move |event| {
        sink.lock()
            .unwrap()
            .push(serde_json::from_str(event.payload()).unwrap());
    });
    events
}

/// A valid request for each command, used to prove every one is reachable.
fn sample_body(command: &str) -> Value {
    match command {
        "forge_copy_text" => json!({ "input": "invite-link" }),
        "forge_open_external" => json!({ "input": "https://linear.app" }),
        "forge_set_unread_count" => json!({ "input": 3 }),
        "forge_set_theme_source" => json!({ "input": "dark" }),
        "forge_show_notification" => {
            json!({ "input": { "id": "n", "title": "T", "body": "B", "path": "/inbox" } })
        }
        "forge_open_window" => json!({ "input": "/settings" }),
        "forge_begin_auth" => json!({ "input": { "returnTo": "/inbox" } }),
        "forge_complete_auth" => json!({ "input": { "token": "code" } }),
        "forge_start_local_runtime_login" => json!({ "input": "codex" }),
        "forge_start_local_runtime_run" => json!({ "input": {
            "runtimeId": "codex",
            "runId": RUN,
            "runtimeSessionId": null,
            "modelId": "gpt-codex",
            "reasoningEffort": "high",
            "message": "Summarize",
            "attachments": [],
        } }),
        "forge_cancel_local_runtime_run" => json!({ "input": RUN }),
        "forge_resolve_local_runtime_approval" => {
            json!({ "input": { "runId": RUN, "approvalId": OTHER, "decision": "approved" } })
        }
        "forge_resolve_local_runtime_tool_call" => {
            json!({ "input": { "runId": RUN, "requestId": OTHER, "success": true, "output": {} } })
        }
        _ => json!({}),
    }
}

#[test]
fn registers_and_scopes_every_bridge_command() {
    let harness = harness_with(Arc::new(EchoRuntimes));
    let window = harness.windows.create("/").unwrap();
    for command in COMMANDS {
        let result = invoke(&window, command, sample_body(command));
        if let Err(error) = &result {
            let message = error.to_string();
            assert!(
                !message.contains("not allowed"),
                "{command} must be granted: {message}"
            );
            assert!(
                !message.contains("not found"),
                "{command} must be registered: {message}"
            );
            assert!(
                message.contains("not available"),
                "{command} may only fail as a later milestone: {message}"
            );
        }
        for origin in [
            "https://evil.test",
            "http://forge.example",
            "https://forge.example.evil.test",
        ] {
            let denied = error_text(invoke_from(&window, origin, command, sample_body(command)));
            assert!(
                denied.contains("not allowed"),
                "{command} from {origin}: {denied}"
            );
        }
    }
}

#[test]
fn rejects_windows_the_host_did_not_create() {
    let harness = harness();
    let foreign = WebviewWindowBuilder::new(
        &harness.app,
        "preview",
        WebviewUrl::External(ORIGIN.parse().unwrap()),
    )
    .build()
    .unwrap();
    assert!(error_text(invoke(&foreign, "forge_get_runtime", json!({}))).contains("not allowed"));
}

#[test]
fn rejects_a_window_that_navigated_away_from_the_application_origin() {
    let harness = harness();
    let window = harness.windows.create("/").unwrap();
    window
        .navigate("https://evil.test/".parse().unwrap())
        .unwrap();
    let message = error_text(invoke(
        &window,
        "forge_copy_text",
        json!({ "input": "secret" }),
    ));
    assert_eq!(
        message,
        "Desktop bridge call came from an untrusted origin."
    );
    assert!(harness.effects.calls().is_empty());
}

#[test]
fn reports_the_macos_runtime_and_only_implemented_capabilities() {
    let harness = harness();
    let window = harness.windows.create("/").unwrap();
    assert_eq!(
        invoke(&window, "forge_get_runtime", json!({})).unwrap(),
        json!({
            "platform": "macos",
            "hostVersion": "0.1.0",
            "capabilities": ["deep-links", "dock-badge", "multi-window", "native-notifications"],
        })
    );
    let full = harness_with(Arc::new(EchoRuntimes));
    let window = full.windows.create("/").unwrap();
    let runtime = invoke(&window, "forge_get_runtime", json!({})).unwrap();
    assert_eq!(
        runtime["capabilities"],
        json!([
            "deep-links",
            "dock-badge",
            "multi-window",
            "local-agent-runtimes",
            "native-notifications"
        ])
    );
}

#[test]
fn validates_input_before_any_native_effect() {
    let harness = harness();
    let window = harness.windows.create("/").unwrap();
    let rejected = [
        ("forge_copy_text", json!({ "input": "x".repeat(1_000_001) })),
        ("forge_copy_text", json!({})),
        (
            "forge_open_external",
            json!({ "input": "javascript:alert(1)" }),
        ),
        (
            "forge_open_external",
            json!({ "input": "file:///etc/passwd" }),
        ),
        ("forge_set_unread_count", json!({ "input": -1 })),
        ("forge_set_unread_count", json!({ "input": 1.5 })),
        ("forge_set_theme_source", json!({ "input": "midnight" })),
        (
            "forge_show_notification",
            json!({ "input": { "id": "n", "title": "T", "body": "B", "path": "https://evil.test" } }),
        ),
        (
            "forge_open_window",
            json!({ "input": "/workspace/../login" }),
        ),
        ("forge_open_window", json!({ "input": "//evil.test" })),
    ];
    for (command, body) in rejected {
        assert!(
            invoke(&window, command, body.clone()).is_err(),
            "{command} {body}"
        );
    }
    assert!(harness.effects.calls().is_empty());
    assert_eq!(harness.windows.windows().len(), 1);

    for command in [
        "forge_copy_text",
        "forge_open_external",
        "forge_set_unread_count",
        "forge_set_theme_source",
        "forge_show_notification",
    ] {
        assert_eq!(
            invoke(&window, command, sample_body(command)).unwrap(),
            Value::Null
        );
    }
    assert_eq!(
        harness.effects.calls(),
        [
            "copy invite-link",
            "external https://linear.app",
            "badge 3",
            "theme Dark",
            r#"notify {"id":"n","title":"T","body":"B","path":"/inbox"}"#,
        ]
    );
}

#[test]
fn opens_new_windows_on_canonical_routes() {
    let harness = harness();
    let window = harness.windows.create("/").unwrap();
    invoke(
        &window,
        "forge_open_window",
        json!({ "input": "/settings?tab=ai" }),
    )
    .unwrap();
    let windows = harness.windows.windows();
    assert_eq!(windows.len(), 2);
    assert_eq!(
        windows[1].url().unwrap().as_str(),
        "https://forge.example/settings?tab=ai"
    );
    assert!(windows[1].label().starts_with("forge-"));
}

#[test]
fn keeps_browser_auth_for_milestone_4d_while_validating_now() {
    let harness = harness();
    let window = harness.windows.create("/").unwrap();
    let invalid = error_text(invoke(
        &window,
        "forge_begin_auth",
        json!({ "input": { "returnTo": "https://evil.test" } }),
    ));
    assert_eq!(invalid, "Expected a canonical Forge route");
    for command in [
        "forge_begin_auth",
        "forge_complete_auth",
        "forge_adopt_auth_session",
    ] {
        let message = error_text(invoke(&window, command, sample_body(command)));
        assert_eq!(
            message,
            "Browser authentication is not available in this Forge desktop build."
        );
    }
}

#[test]
fn signs_out_every_window() {
    let harness = harness();
    let first = harness.windows.create("/").unwrap();
    let second = harness.windows.create("/inbox").unwrap();
    let (first_events, second_events) = (record_events(&first), record_events(&second));
    assert_eq!(
        invoke(&first, "forge_sign_out", json!({})).unwrap(),
        Value::Null
    );
    assert_eq!(
        *first_events.lock().unwrap(),
        [json!({ "type": "auth-signed-out" })]
    );
    assert_eq!(
        *second_events.lock().unwrap(),
        [json!({ "type": "auth-signed-out" })]
    );
}

#[test]
fn behaves_like_the_browser_host_without_local_runtimes() {
    let harness = harness();
    let window = harness.windows.create("/").unwrap();
    assert_eq!(
        invoke(&window, "forge_list_local_runtimes", json!({})).unwrap(),
        json!([])
    );
    assert_eq!(
        invoke(
            &window,
            "forge_cancel_local_runtime_run",
            json!({ "input": RUN })
        )
        .unwrap(),
        Value::Null
    );
    assert!(
        error_text(invoke(
            &window,
            "forge_cancel_local_runtime_run",
            json!({ "input": "nope" })
        ))
        .contains("UUID")
    );
    let mut path_run = sample_body("forge_start_local_runtime_run");
    path_run["input"]["cwd"] = json!("/private");
    assert!(error_text(invoke(&window, "forge_start_local_runtime_run", path_run)).contains("cwd"));
}

#[test]
fn routes_local_agent_events_to_the_window_that_started_the_run() {
    let harness = harness_with(Arc::new(EchoRuntimes));
    let starter = harness.windows.create("/agent").unwrap();
    let other = harness.windows.create("/inbox").unwrap();
    let (starter_events, other_events) = (record_events(&starter), record_events(&other));
    let result = invoke(
        &starter,
        "forge_start_local_runtime_run",
        sample_body("forge_start_local_runtime_run"),
    )
    .unwrap();
    assert_eq!(
        result,
        json!({ "runtimeSessionId": "session-1", "runtimeRunId": "run-1" })
    );
    assert_eq!(
        *starter_events.lock().unwrap(),
        [
            json!({ "type": "local-agent-event", "message": { "type": "runtime-event", "runId": RUN } })
        ]
    );
    assert!(other_events.lock().unwrap().is_empty());
}

#[test]
fn navigates_deep_links_in_the_focused_window_or_queues_them() {
    let harness = harness();
    let window = harness.windows.create("/").unwrap();
    handle_deep_link(
        harness.app.handle(),
        "forge://workspace/projects?view=active",
    );
    assert_eq!(
        window.url().unwrap().as_str(),
        "https://forge.example/workspace/projects?view=active"
    );
    handle_deep_link(harness.app.handle(), "forge://workspace/%2e%2e/login");
    handle_deep_link(harness.app.handle(), "https://evil.test/inbox");
    assert_eq!(
        window.url().unwrap().as_str(),
        "https://forge.example/workspace/projects?view=active"
    );

    let early = mock_builder()
        .manage(PendingRoutes::default())
        .build(tauri::generate_context!(test = true))
        .unwrap();
    handle_deep_link(early.handle(), "forge://inbox");
    assert_eq!(
        *early.state::<PendingRoutes>().0.lock().unwrap(),
        ["/inbox"]
    );
}

#[test]
fn sends_menu_commands_to_the_focused_window_only() {
    let harness = harness();
    let first = harness.windows.create("/").unwrap();
    let second = harness.windows.create("/inbox").unwrap();
    let (first_events, second_events) = (record_events(&first), record_events(&second));
    let bridge = harness.app.state::<Bridge>();
    crate::menu::dispatch(
        crate::menu::action_for("open-preferences").unwrap(),
        bridge.windows.as_ref(),
        bridge.effects.as_ref(),
        bridge.updates.as_ref(),
    );
    // Neither mock window reports focus, so Electron's fallback picks the first.
    assert_eq!(
        *first_events.lock().unwrap(),
        [json!({ "type": "command", "command": "open-preferences" })]
    );
    assert!(second_events.lock().unwrap().is_empty());
    crate::menu::dispatch(
        crate::menu::action_for("open-in-browser").unwrap(),
        bridge.windows.as_ref(),
        bridge.effects.as_ref(),
        bridge.updates.as_ref(),
    );
    assert_eq!(harness.effects.calls(), ["external https://forge.example/"]);
    assert!(harness.opened.lock().unwrap().is_empty());
}
