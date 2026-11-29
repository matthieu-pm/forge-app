use async_trait::async_trait;
use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{Response, StatusCode},
    routing::post,
};
use forge_agent_runtime::{
    Error, Result,
    auth::Channel,
    callback::PeerIdentity,
    model::{
        stream::{Completion, Delta},
        transport::{HttpModel, Model, Sink, Turn},
    },
    sandbox::Cancellation,
};
use forge_core::agents::tokens::{Kind, mint};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::{sync::Notify, time::Instant};
use url::Url;
const RUN: &str = "00000000-0000-4000-8000-000000000001";
fn channel(provider: &str) -> Channel {
    let secret = "public-model-transport-fixture-secret";
    let token=mint(secret,Kind::RuntimeChannel,json!({"sub":"fixture-user","workspaceId":"fixture-workspace","runId":RUN,"correlationId":RUN,"forgeCapabilityToken":"public-capability-token","forgeModelAccessToken":"public-model-access-token","provider":provider,"modelId":"bound-model","reasoningEffort":"medium"}),1000,900.).unwrap();
    Channel::verify(secret, &format!("Bearer {token}"), 1001).unwrap()
}
fn fixture(protocol: &str) -> Vec<Value> {
    serde_json::from_str::<Value>(include_str!("../../../reference-fixtures.json")).unwrap()["modelStreams"].as_array().unwrap().iter().find(|v|v["protocol"]==protocol&&v["mode"]=="mixed").unwrap()["events"].as_array().unwrap().clone()
}
fn wire(protocol: &str) -> Vec<u8> {
    fixture(protocol)
        .iter()
        .map(|v| {
            format!(
                "data: {}\r\n\r\n",
                v.as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| serde_json::to_string(v).unwrap())
            )
        })
        .collect::<String>()
        .into_bytes()
}
struct Provider {
    wire: Vec<u8>,
    status: StatusCode,
    mime: &'static str,
    stall: bool,
    requests: Mutex<Vec<Value>>,
    continuation: Mutex<Option<Vec<u8>>>,
    script: Mutex<std::collections::VecDeque<(Vec<u8>, bool)>>,
}
async fn handle(State(state): State<Arc<Provider>>, request: Request) -> Response<Body> {
    let (parts, body) = request.into_parts();
    let bytes = to_bytes(body, 4 * 1024 * 1024).await.unwrap();
    state.requests.lock().unwrap().push(json!({"path":parts.uri.to_string(),"authorization":parts.headers.get("authorization").unwrap().to_str().unwrap(),"correlation":parts.headers.get("x-correlation-id").unwrap().to_str().unwrap(),"run":parts.headers.get("x-forge-agent-run-id").unwrap().to_str().unwrap(),"workspace":parts.headers.get("x-forge-workspace-id").unwrap().to_str().unwrap(),"peer":parts.headers.get("x-vercel-trusted-oidc-idp-token").map(|v|v.to_str().unwrap()),"body":serde_json::from_slice::<Value>(&bytes).unwrap()}));
    if parts.uri.path().starts_with("/api/agent/capabilities/") {
        let team = json!({"id":RUN,"slug":"forge","identifier":"FOR","name":"Forge","timezone":"Europe/Paris","description":"Fixture","privateExtra":"strip-this-field"});
        return Response::builder()
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(&team).unwrap()))
            .unwrap();
    }
    let next = if state.requests.lock().unwrap().len() > 1 {
        state.continuation.lock().unwrap().clone()
    } else {
        None
    };
    let scripted = state.script.lock().unwrap().pop_front();
    let (wire, stall) = scripted
        .as_ref()
        .map(|(bytes, stall)| (bytes, *stall))
        .unwrap_or_else(|| (next.as_ref().unwrap_or(&state.wire), state.stall));
    let chunks: Vec<_> = wire
        .chunks(7)
        .map(|v| Ok::<_, std::io::Error>(v.to_vec()))
        .collect();
    let source = stream::iter(chunks).chain(stream::unfold(stall, |stall| async move {
        if stall {
            std::future::pending::<()>().await;
        }
        None::<(std::result::Result<Vec<u8>, std::io::Error>, bool)>
    }));
    Response::builder()
        .status(state.status)
        .header("content-type", state.mime)
        .header("location", "http://127.0.0.1:9/private")
        .body(Body::from_stream(source))
        .unwrap()
}
struct Server {
    state: Arc<Provider>,
    origin: Url,
    task: tokio::task::JoinHandle<()>,
}
impl Server {
    async fn new(wire: Vec<u8>, status: StatusCode, mime: &'static str, stall: bool) -> Self {
        let state = Arc::new(Provider {
            wire,
            status,
            mime,
            stall,
            requests: Mutex::new(vec![]),
            continuation: Mutex::new(None),
            script: Mutex::default(),
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let app = Router::new()
            .route("/api/agent/runtime/model/{*path}", post(handle))
            .route("/api/agent/capabilities/{capability}", post(handle))
            .with_state(state.clone());
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        Self {
            state,
            origin: Url::parse(&format!("http://{address}/ignored?discard=true#fragment")).unwrap(),
            task,
        }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}
#[derive(Default)]
struct Recording {
    events: Vec<Delta>,
    entered: Option<Arc<Notify>>,
    pending: bool,
    fail: bool,
}
#[async_trait]
impl Sink for Recording {
    async fn emit(&mut self, delta: Delta) -> Result<()> {
        self.events.push(delta);
        if let Some(entered) = &self.entered {
            entered.notify_one();
        }
        if self.pending {
            std::future::pending::<()>().await;
        }
        if self.fail {
            return Err(Error("Event persistence failed."));
        }
        Ok(())
    }
}
struct Identity {
    calls: AtomicUsize,
    pending: bool,
    entered: Notify,
    dropped: Arc<AtomicUsize>,
}
impl Default for Identity {
    fn default() -> Self {
        Self {
            calls: AtomicUsize::new(0),
            pending: false,
            entered: Notify::new(),
            dropped: Arc::new(AtomicUsize::new(0)),
        }
    }
}
struct Guard(Arc<AtomicUsize>);
impl Drop for Guard {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}
#[async_trait]
impl PeerIdentity for Identity {
    async fn token(&self) -> Result<String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.entered.notify_one();
        let _guard = Guard(self.dropped.clone());
        if self.pending {
            std::future::pending::<()>().await;
        }
        Ok("public-reviewed-peer-token".into())
    }
}
async fn generate(
    model: &HttpModel,
    provider: &str,
    cancel: &Cancellation,
    sink: &mut dyn Sink,
    deadline: Instant,
) -> Result<Completion> {
    let prompt = [json!({"role":"user","content":[{"type":"text","text":"Hello"}]})];
    model
        .generate(
            &channel(provider),
            Turn {
                prompt: &prompt,
                tools: &[],
                max_output_tokens: Some(1024),
                deadline,
                purpose: forge_agent_runtime::model::transport::Purpose::Response,
            },
            cancel,
            sink,
        )
        .await
}
#[tokio::test]
async fn all_protocols_use_the_bound_proxy_credentials_and_preserve_fragmented_unicode() {
    for (protocol, provider, path) in [
        ("responses", "openai", "responses"),
        ("chat", "custom-openai", "chat/completions"),
        ("anthropic", "anthropic", "messages"),
    ] {
        let server = Server::new(
            wire(protocol),
            StatusCode::OK,
            "text/event-stream; charset=utf-8",
            false,
        )
        .await;
        let identity = Arc::new(Identity::default());
        let model = HttpModel::new(
            server.origin.clone(),
            Some((server.origin.clone(), identity.clone())),
        )
        .unwrap();
        let mut sink = Recording::default();
        let result = generate(
            &model,
            provider,
            &Cancellation::default(),
            &mut sink,
            Instant::now() + Duration::from_secs(5),
        )
        .await
        .unwrap();
        assert_eq!(
            result.content.iter().find(|v| v["type"] == "text").unwrap()["text"],
            "Hello hé😀"
        );
        assert_eq!(
            result
                .content
                .iter()
                .filter(|v| v["type"] == "tool-call")
                .count(),
            1
        );
        assert_eq!(identity.calls.load(Ordering::SeqCst), 1);
        let requests = server.state.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        let request = &requests[0];
        assert_eq!(request["path"], format!("/api/agent/runtime/model/{path}"));
        assert_eq!(request["authorization"], "Bearer public-model-access-token");
        assert_eq!(request["peer"], "public-reviewed-peer-token");
        assert_eq!(request["run"], RUN);
        assert_eq!(request["correlation"], RUN);
        assert_eq!(request["workspace"], "fixture-workspace");
        assert_eq!(request["body"]["model"], "bound-model");
        assert!(
            !serde_json::to_string(request)
                .unwrap()
                .contains("capability-token")
        );
    }
}
#[tokio::test]
async fn redirects_error_bodies_wrong_mime_and_truncated_frames_never_complete() {
    for (body, status, mime) in [
        (
            b"sk-private-provider-error".to_vec(),
            StatusCode::BAD_GATEWAY,
            "text/event-stream",
        ),
        (
            wire("chat"),
            StatusCode::TEMPORARY_REDIRECT,
            "text/event-stream",
        ),
        (wire("chat"), StatusCode::OK, "application/json"),
        (
            b"data: {\"choices\":[]}".to_vec(),
            StatusCode::OK,
            "text/event-stream",
        ),
        (
            b"data: \xff\n\n".to_vec(),
            StatusCode::OK,
            "text/event-stream",
        ),
    ] {
        let server = Server::new(body, status, mime, false).await;
        let model = HttpModel::new(server.origin.clone(), None).unwrap();
        let error = generate(
            &model,
            "custom-openai",
            &Cancellation::default(),
            &mut Recording::default(),
            Instant::now() + Duration::from_secs(5),
        )
        .await
        .err()
        .unwrap();
        assert!(!error.to_string().contains("sk-private"));
        assert_eq!(server.state.requests.lock().unwrap().len(), 1);
    }
}
#[tokio::test]
async fn deadline_and_cancellation_cover_stalled_network_and_sink_backpressure() {
    for pending_sink in [false, true] {
        let server = Server::new(wire("chat"), StatusCode::OK, "text/event-stream", true).await;
        let entered = Arc::new(Notify::new());
        let cancel = Cancellation::default();
        let task_cancel = cancel.clone();
        let task_entered = entered.clone();
        let model = HttpModel::new(server.origin.clone(), None).unwrap();
        let task = tokio::spawn(async move {
            let mut sink = Recording {
                entered: Some(task_entered),
                pending: pending_sink,
                ..Recording::default()
            };
            generate(
                &model,
                "custom-openai",
                &task_cancel,
                &mut sink,
                Instant::now() + Duration::from_secs(10),
            )
            .await
        });
        tokio::time::timeout(Duration::from_secs(5), entered.notified())
            .await
            .unwrap();
        cancel.cancel();
        let error = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap()
            .err()
            .unwrap();
        assert!(error.to_string().contains("cancelled"));
        let model = HttpModel::new(server.origin.clone(), None).unwrap();
        let mut sink = Recording {
            pending: pending_sink,
            ..Recording::default()
        };
        let error = generate(
            &model,
            "custom-openai",
            &Cancellation::default(),
            &mut sink,
            Instant::now() + Duration::from_millis(100),
        )
        .await
        .err()
        .unwrap();
        assert!(error.to_string().contains("timed out"));
    }
}
#[tokio::test]
async fn revoked_or_expired_work_and_unreviewed_origins_do_not_acquire_credentials() {
    let identity = Arc::new(Identity::default());
    let origin = Url::parse("http://127.0.0.1:9").unwrap();
    assert!(
        HttpModel::new(
            origin.clone(),
            Some((
                Url::parse("https://different.test").unwrap(),
                identity.clone()
            ))
        )
        .is_err()
    );
    assert!(
        HttpModel::new(
            Url::parse("https://user:password@forge.test").unwrap(),
            None
        )
        .is_err()
    );
    let model = HttpModel::new(origin.clone(), Some((origin, identity.clone()))).unwrap();
    let cancel = Cancellation::default();
    cancel.cancel();
    assert!(
        generate(
            &model,
            "openai",
            &cancel,
            &mut Recording::default(),
            Instant::now() + Duration::from_secs(10)
        )
        .await
        .is_err()
    );
    assert!(
        generate(
            &model,
            "openai",
            &Cancellation::default(),
            &mut Recording::default(),
            Instant::now()
        )
        .await
        .is_err()
    );
    assert_eq!(identity.calls.load(Ordering::SeqCst), 0);
}
#[tokio::test]
async fn credential_acquisition_is_cancelled_and_sink_failures_stop_generation() {
    let identity = Arc::new(Identity {
        pending: true,
        ..Identity::default()
    });
    let origin = Url::parse("http://127.0.0.1:9").unwrap();
    let model = HttpModel::new(origin.clone(), Some((origin, identity.clone()))).unwrap();
    let cancel = Cancellation::default();
    let task_cancel = cancel.clone();
    let task = tokio::spawn(async move {
        generate(
            &model,
            "openai",
            &task_cancel,
            &mut Recording::default(),
            Instant::now() + Duration::from_secs(10),
        )
        .await
    });
    tokio::time::timeout(Duration::from_secs(5), identity.entered.notified())
        .await
        .unwrap();
    cancel.cancel();
    assert!(task.await.unwrap().is_err());
    assert_eq!(identity.dropped.load(Ordering::SeqCst), 1);
    let server = Server::new(wire("chat"), StatusCode::OK, "text/event-stream", false).await;
    let model = HttpModel::new(server.origin.clone(), None).unwrap();
    let mut sink = Recording {
        fail: true,
        ..Recording::default()
    };
    assert!(
        generate(
            &model,
            "custom-openai",
            &Cancellation::default(),
            &mut sink,
            Instant::now() + Duration::from_secs(5)
        )
        .await
        .is_err()
    );
    assert_eq!(sink.events.len(), 1);
}

struct TurnJournal(
    Mutex<(forge_agent_runtime::engine::State, Vec<Value>)>,
    Notify,
);
#[async_trait]
impl forge_agent_runtime::engine::Journal for TurnJournal {
    async fn guard(&self, revision: u64) -> Result<()> {
        if self.0.lock().unwrap().0.revision() == revision {
            Ok(())
        } else {
            Err(Error("Stale private output."))
        }
    }
    async fn commit(
        &self,
        expected: u64,
        next: &forge_agent_runtime::engine::State,
        events: &[Value],
    ) -> Result<()> {
        let mut data = self.0.lock().unwrap();
        if data.0.revision() != expected {
            return Err(Error("Stale turn."));
        }
        data.0 = next.clone();
        data.1.extend_from_slice(events);
        self.1.notify_one();
        Ok(())
    }
    async fn append(&self, revision: u64, event: Value) -> Result<()> {
        let mut data = self.0.lock().unwrap();
        if data.0.revision() != revision {
            return Err(Error("Stale output."));
        }
        data.1.push(event);
        Ok(())
    }
}
#[tokio::test]
async fn native_http_model_and_capability_transports_complete_a_real_turn_for_each_protocol() {
    use forge_agent_runtime::{
        callback::HttpCapabilities,
        engine::{Engine, Phase, State as AgentState},
        execution::Features,
        tools::Executor,
    };
    let fixtures: Value =
        serde_json::from_str(include_str!("../../../reference-fixtures.json")).unwrap();
    for (protocol, provider) in [
        ("responses", "openai"),
        ("chat", "custom-openai"),
        ("anthropic", "anthropic"),
    ] {
        let server = Server::new(wire(protocol), StatusCode::OK, "text/event-stream", false).await;
        let events = fixtures["modelStreams"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["protocol"] == protocol && v["mode"] == "text")
            .unwrap()["events"]
            .as_array()
            .unwrap();
        let final_wire = events
            .iter()
            .map(|v| {
                format!(
                    "data: {}\n\n",
                    v.as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| serde_json::to_string(v).unwrap())
                )
            })
            .collect::<String>()
            .into_bytes();
        *server.state.continuation.lock().unwrap() = Some(final_wire);
        let channel = channel(provider);
        let mut state = AgentState::new(
            &channel,
            vec![json!({"role":"user","content":[{"type":"text","text":"Get the Forge team."}]})],
        )
        .unwrap();
        let journal = TurnJournal(Mutex::new((state.clone(), vec![])), Notify::new());
        let engine = Engine::new(
            Arc::new(HttpModel::new(server.origin.clone(), None).unwrap()),
            Arc::new(Executor {
                capabilities: Arc::new(HttpCapabilities::new(server.origin.clone(), None).unwrap()),
                sandbox: None,
                features: Features::default(),
            }),
        );
        assert_eq!(
            engine
                .drive(
                    &channel,
                    &mut state,
                    &journal,
                    &Cancellation::default(),
                    Instant::now() + Duration::from_secs(5)
                )
                .await
                .unwrap(),
            Phase::Complete
        );
        let requests = server.state.requests.lock().unwrap();
        assert_eq!(requests.len(), 3);
        assert_eq!(requests[1]["path"], "/api/agent/capabilities/teams.get");
        assert_eq!(
            requests[1]["authorization"],
            "Bearer public-capability-token"
        );
        assert_eq!(
            requests[1]["body"],
            json!({"version":"1","input":{"slug":"forge"}})
        );
        assert_eq!(
            state.history()[3]["content"][0]["output"]["value"]["name"],
            "Forge"
        );
        assert!(
            state.history()[3]["content"][0]["output"]["value"]
                .get("privateExtra")
                .is_none()
        );
        let model_history = serde_json::to_string(&requests[2]["body"]).unwrap();
        assert!(model_history.contains("Fixture"));
        assert!(!model_history.contains("strip-this-field"));
        assert_eq!(
            state.history().last().unwrap()["content"][0]["text"],
            "Hello hé😀"
        );
    }
}

#[tokio::test]
async fn structured_child_tool_accepts_scalar_arguments_only_when_offered() {
    let prompt = [json!({"role":"user","content":[{"type":"text","text":"Return the answer."}]})];
    let descriptor =
        [json!({"type":"function","name":"final_output","inputSchema":{"type":"integer"}})];
    for (name, offered, valid) in [
        ("final_output", true, true),
        ("final_output", false, false),
        ("get_team", true, false),
    ] {
        let events = [
            json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"result","type":"function","function":{"name":name,"arguments":"42"}}]}}]}),
            json!({"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}),
        ];
        let body = events
            .iter()
            .map(|event| format!("data: {event}\n\n"))
            .collect::<String>()
            + "data: [DONE]\n\n";
        let server = Server::new(
            body.into_bytes(),
            StatusCode::OK,
            "text/event-stream",
            false,
        )
        .await;
        let model = HttpModel::new(server.origin.clone(), None).unwrap();
        let result = model
            .generate(
                &channel("custom-openai"),
                Turn {
                    prompt: &prompt,
                    tools: if offered { &descriptor } else { &[] },
                    max_output_tokens: Some(20),
                    deadline: Instant::now() + Duration::from_secs(10),
                    purpose: forge_agent_runtime::model::transport::Purpose::Response,
                },
                &Cancellation::default(),
                &mut Recording::default(),
            )
            .await;
        assert_eq!(result.is_ok(), valid);
        if let Ok(completion) = result {
            assert_eq!(completion.content[0]["input"], 42);
        }
    }
}

#[tokio::test]
async fn reported_anthropic_usage_survives_interrupted_root_and_child_streams() {
    use forge_agent_runtime::{
        callback::HttpCapabilities,
        engine::{Engine, Phase, State as AgentState},
        execution::Features,
        tools::Executor,
    };

    fn response(mode: &str, interrupted: bool) -> Vec<u8> {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../reference-fixtures.json")).unwrap();
        let mut events = fixture["modelStreams"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["protocol"] == "anthropic" && v["mode"] == mode)
            .unwrap()["events"]
            .as_array()
            .unwrap()
            .clone();
        if mode == "tool" {
            events[1]["content_block"]["name"] = json!("agent");
            events[2]["delta"]["partial_json"] = json!("{\"message\":");
            events[3]["delta"]["partial_json"] = json!("\"Answer once\"}");
        }
        if interrupted {
            // The provider has reported both input and output, but has not
            // terminally acknowledged its answer with message_stop.
            assert_eq!(events.pop().unwrap()["type"], "message_stop");
            let last = events.last_mut().unwrap();
            last["usage"]["output_tokens"] = json!(4);
            last["delta"] = json!({});
            // Repeated cumulative observations represent the same work.
            let repeated = last.clone();
            events.push(repeated);
        }
        events
            .iter()
            .map(|v| format!("data: {v}\n\n"))
            .collect::<String>()
            .into_bytes()
    }
    for child in [false, true] {
        let server = Server::new(vec![], StatusCode::OK, "text/event-stream", false).await;
        {
            let mut script = server.state.script.lock().unwrap();
            if child {
                script.push_back((response("tool", false), false));
            }
            script.push_back((response("text", true), true));
            script.push_back((response("text", false), false));
            if child {
                script.push_back((response("text", false), false));
            }
        }
        let channel = channel("anthropic");
        let mut state = AgentState::new(
            &channel,
            vec![json!({"role":"user","content":[{"type":"text","text":"Answer."}]})],
        )
        .unwrap();
        let journal = TurnJournal(Mutex::new((state.clone(), vec![])), Notify::new());
        let engine = Engine::new(
            Arc::new(HttpModel::new(server.origin.clone(), None).unwrap()),
            Arc::new(Executor {
                capabilities: Arc::new(HttpCapabilities::new(server.origin.clone(), None).unwrap()),
                sandbox: None,
                features: Features::default(),
            }),
        );
        let deadline = Instant::now() + Duration::from_secs(10);
        let cancel = Cancellation::default();
        let interrupted_usage = if child { (26, 9) } else { (13, 4) };
        // Dropping the pending owner also drops all borrowed child futures.
        tokio::select! {
            phase = engine.drive(&channel, &mut state, &journal, &cancel, deadline) => panic!("stream ended before owner replacement: {phase:?}"),
            () = async {
                loop {
                    if journal.0.lock().unwrap().0.usage() == interrupted_usage {
                        break;
                    }
                    journal.1.notified().await;
                }
            } => {}
        }
        state = AgentState::restore(journal.0.lock().unwrap().0.snapshot(), &channel).unwrap();
        assert_eq!(state.usage(), interrupted_usage);
        assert_eq!(
            engine
                .drive(&channel, &mut state, &journal, &cancel, deadline)
                .await
                .unwrap(),
            Phase::Complete
        );
        let attempts = if child { 4 } else { 2 };
        let expected = (13 * attempts, 5 * attempts - 1);
        assert_eq!(
            server.state.requests.lock().unwrap().len(),
            attempts as usize
        );
        assert_eq!(state.usage(), expected);
        let public = journal
            .0
            .lock()
            .unwrap()
            .1
            .iter()
            .enumerate()
            .flat_map(|(i, e)| {
                forge_core::agents::eve::normalize(e.clone(), "partial-fixture", Some(i as f64))
                    .unwrap()
            })
            .filter(|e| e["type"] == "run.usage")
            .collect::<Vec<_>>();
        let sum = |key: &str| {
            public
                .iter()
                .map(|e| e["payload"][key].as_u64().unwrap())
                .sum::<u64>()
        };
        assert_eq!((sum("inputTokens"), sum("outputTokens")), expected);
        assert_eq!(
            (sum("cachedInputTokens"), sum("cacheWriteTokens")),
            (2 * attempts, attempts)
        );
    }
}
