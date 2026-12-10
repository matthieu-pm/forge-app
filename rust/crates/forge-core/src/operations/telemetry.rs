//! Bounded telemetry transport. This is a projection, never a recursive
//! scrubber: errors, stacks, URLs, headers and bodies cannot enter the sink.
//! New fields must be reviewed here.
use super::Env;
use crate::canonical::javascript_stringify;
use futures_core::Stream;
use serde_json::{Map, Value, json};
use std::{
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::Instant,
};
use uuid::Uuid;

pub const OPERATIONS: [&str; 32] = [
    "http",
    "public_api",
    "agent_http",
    "capability_http",
    "model_proxy",
    "issues.write",
    "runtime.issue-worker",
    "teams.create",
    "teams.update",
    "teams.archive",
    "teams.restore",
    "teams.join",
    "teams.leave",
    "capability.invoke",
    "agent.run",
    "invitation.start",
    "invitation.claim",
    "invitation.deliver",
    "invitation.complete",
    "invitation.fail",
    "mail.send",
    "calls.sync",
    "calls.summary",
    "agent.retention",
    "product.retention",
    "issues.retention",
    "inbox.delivery",
    "operations.monitor",
    "jobs.run",
    "workflow.health",
    "runtime.authenticate",
    "runtime.callback",
];
pub const EVENTS: [&str; 15] = [
    "api.mutation",
    "request.completed",
    "request.failed",
    "operation.started",
    "operation.completed",
    "operation.failed",
    "operation.rejected",
    "run.linked",
    "run.usage",
    "run.failed",
    "run.finished",
    "job.health",
    "lease.acquired",
    "lease.skipped",
    "lease.released",
];
pub const ERROR_CODES: [&str; 41] = [
    "INTERNAL_ERROR",
    "ISSUE_WRITE_FAILED",
    "WORKER_EXECUTION_FAILED",
    "INVALID_INPUT",
    "FORBIDDEN",
    "UNAUTHORIZED",
    "NOT_FOUND",
    "RATE_LIMITED",
    "CONFLICT",
    "ABORTED",
    "TIMEOUT",
    "DATABASE_UNAVAILABLE",
    "CAPABILITY_EXECUTION_FAILED",
    "INVALID_CAPABILITY_INPUT",
    "CAPABILITY_NOT_FOUND",
    "CAPABILITY_RESULT_TOO_LARGE",
    "POLICY_BLOCKED",
    "IDEMPOTENCY_KEY_REQUIRED",
    "APPROVAL_REQUIRED",
    "APPROVAL_UNAVAILABLE",
    "APPROVAL_INVALID",
    "APPROVAL_NOT_FOUND",
    "APPROVAL_BINDING_MISMATCH",
    "APPROVAL_EXPIRED",
    "APPROVAL_ALREADY_RESOLVED",
    "RUN_BINDING_MISMATCH",
    "IDEMPOTENCY_KEY_CONFLICT",
    "IDEMPOTENCY_IN_PROGRESS",
    "RUNTIME_EXECUTION_FAILED",
    "STREAM_FAILED",
    "RUN_WALL_CLOCK_LIMIT",
    "INPUT_TOKEN_LIMIT",
    "OUTPUT_TOKEN_LIMIT",
    "BUDGET_EXCEEDED",
    "WORKFLOW_START_FAILED",
    "WORKFLOW_EXECUTION_FAILED",
    "EMAIL_DELIVERY_FAILED",
    "JOB_FAILED",
    "JOB_LEASE_LOST",
    "JOB_RECONCILIATION_REQUIRED",
    "COMMAND_REJECTED",
];
pub const IDS: [&str; 6] = [
    "correlationId",
    "requestId",
    "commandId",
    "runId",
    "jobId",
    "businessRunId",
];
pub const MEASURES: [&str; 11] = [
    "durationMs",
    "queueAgeMs",
    "leaseAgeMs",
    "costMicros",
    "inputTokens",
    "outputTokens",
    "cachedInputTokens",
    "count",
    "failures",
    "attempt",
    "status",
];
const MAX_SAFE: f64 = 9_007_199_254_740_991.;

pub fn valid_id(value: &str) -> bool {
    let b = value.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => *c == b'-',
            _ => c.is_ascii_hexdigit(),
        })
}

/// Ordered correlation identifiers. Insertion order is part of the emitted
/// record, so this mirrors JavaScript object key order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Correlation(Vec<(&'static str, String)>);

impl Correlation {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.as_str())
    }
    /// Object spread: an existing key keeps its position, new keys append.
    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        let Some(key) = IDS.iter().find(|k| **k == key) else {
            return;
        };
        match self.0.iter_mut().find(|(k, _)| k == key) {
            Some(entry) => entry.1 = value.into(),
            None => self.0.push((key, value.into())),
        }
    }
    pub fn with(mut self, key: &str, value: impl Into<String>) -> Self {
        self.set(key, value);
        self
    }
    /// Keeps only well-formed identifiers, in the reviewed key order.
    pub fn project(&self) -> Self {
        let mut projected = Self::default();
        for key in IDS {
            if let Some(value) = self.get(key).filter(|v| valid_id(v)) {
                projected.set(key, value);
            }
        }
        projected
    }
    fn extend(&mut self, other: &Self) {
        for (key, value) in &other.0 {
            self.set(key, value.clone());
        }
    }
    pub fn to_value(&self) -> Value {
        Value::Object(
            self.0
                .iter()
                .map(|(k, v)| ((*k).to_owned(), Value::String(v.clone())))
                .collect(),
        )
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[derive(Debug, Clone, Default)]
pub struct Data {
    pub correlation: Correlation,
    pub measures: Vec<(&'static str, f64)>,
    pub error_code: Option<String>,
    pub outcome: Option<String>,
}

impl Data {
    pub fn measure(mut self, key: &'static str, value: f64) -> Self {
        self.measures.push((key, value));
        self
    }
    pub fn error(mut self, code: &str) -> Self {
        self.error_code = Some(code.into());
        self
    }
}

pub fn bounded_error_code(value: Option<&str>, fallback: &str) -> &'static str {
    let known = |code: &str| ERROR_CODES.iter().find(|c| **c == code).copied();
    value
        .and_then(known)
        .or_else(|| known(fallback))
        .unwrap_or("INTERNAL_ERROR")
}

/// Classifies only an explicit code; messages, causes and sources may contain
/// payloads and are never read.
pub fn classify(code: Option<&str>) -> &'static str {
    match code {
        Some("ECONNREFUSED" | "ECONNRESET" | "57P01" | "53300") => "DATABASE_UNAVAILABLE",
        Some(code) => bounded_error_code(Some(code), "INTERNAL_ERROR"),
        None => "INTERNAL_ERROR",
    }
}

/// The emitted record, or `None` for an unreviewed event/operation.
pub fn record(
    event: &str,
    operation: &str,
    data: &Data,
    current: &Correlation,
    env: &Env,
    timestamp: &str,
) -> Option<Value> {
    if !EVENTS.contains(&event) || !OPERATIONS.contains(&operation) {
        return None;
    }
    let mut correlation = current.project();
    correlation.extend(&data.correlation.project());
    if correlation.get("correlationId").is_none()
        && let Some(fallback) = ["runId", "businessRunId", "jobId", "requestId"]
            .iter()
            .find_map(|k| correlation.get(k).map(str::to_owned))
    {
        correlation.set("correlationId", fallback);
    }
    let mut record = Map::new();
    record.insert("schemaVersion".into(), json!(1));
    record.insert("event".into(), json!(format!("forge.{event}")));
    record.insert("timestamp".into(), json!(timestamp));
    record.insert("operation".into(), json!(operation));
    record.insert(
        "service".into(),
        json!(if operation.starts_with("runtime.") {
            "runtime"
        } else {
            "app"
        }),
    );
    for (key, value) in &correlation.0 {
        record.insert((*key).into(), json!(value));
    }
    if let Some(deployment) = env.get("VERCEL_DEPLOYMENT_ID").filter(|d| {
        d.strip_prefix("dpl_").is_some_and(|r| {
            (1..=100).contains(&r.len()) && r.bytes().all(|b| b.is_ascii_alphanumeric())
        })
    }) {
        record.insert("deploymentId".into(), json!(deployment));
    }
    let revision = env
        .get("FORGE_SOURCE_REVISION")
        .or_else(|| env.get("VERCEL_GIT_COMMIT_SHA"));
    if let Some(revision) = revision.filter(|r| super::is_hex(r, 40, true)) {
        record.insert("sourceRevision".into(), json!(revision));
    }
    for key in MEASURES {
        if let Some((_, value)) = data.measures.iter().rev().find(|(k, _)| *k == key)
            && value.is_finite()
            && (0. ..=MAX_SAFE).contains(value)
        {
            record.insert(key.into(), json!(value));
        }
    }
    if let Some(outcome) = data
        .outcome
        .as_deref()
        .filter(|o| ["succeeded", "replayed", "rejected"].contains(o))
    {
        record.insert("outcome".into(), json!(outcome));
    }
    if let Some(code) = &data.error_code {
        record.insert(
            "errorCode".into(),
            json!(bounded_error_code(Some(code), "INTERNAL_ERROR")),
        );
    }
    Some(Value::Object(record))
}

type Sink = Arc<Mutex<Vec<String>>>;

tokio::task_local! {
    static CONTEXT: Correlation;
    static ACTIVE_REQUEST: ();
    static CAPTURE: Sink;
}

pub fn current() -> Correlation {
    CONTEXT.try_with(Clone::clone).unwrap_or_default()
}

fn environment() -> Env {
    [
        "VERCEL_DEPLOYMENT_ID",
        "FORGE_SOURCE_REVISION",
        "VERCEL_GIT_COMMIT_SHA",
    ]
    .into_iter()
    .filter_map(|k| std::env::var(k).ok().map(|v| (k.to_owned(), v)))
    .collect()
}

/// Diagnostic sink failure never changes a business outcome.
pub fn emit(event: &str, operation: &str, data: Data) {
    let timestamp = super::time::iso(super::time::now_millis());
    let Some(record) = record(
        event,
        operation,
        &data,
        &current(),
        &environment(),
        &timestamp,
    ) else {
        return;
    };
    let line = javascript_stringify(&record);
    if CAPTURE
        .try_with(|sink| {
            if let Ok(mut lines) = sink.lock() {
                lines.push(line.clone());
            }
        })
        .is_err()
    {
        println!("{line}");
    }
}

/// Test/acceptance capture of emitted records for one task scope.
pub async fn capture<F: Future>(run: F) -> (F::Output, Vec<String>) {
    let sink: Sink = Arc::default();
    let output = CAPTURE.scope(sink.clone(), run).await;
    let lines = sink.lock().map(|l| l.clone()).unwrap_or_default();
    (output, lines)
}

fn child(value: &Correlation) -> Correlation {
    let parent = current();
    let mut next = Correlation::default();
    next.set(
        "correlationId",
        parent
            .get("correlationId")
            .map_or_else(|| Uuid::new_v4().to_string(), str::to_owned),
    );
    next.extend(&parent);
    next.extend(&value.project());
    next
}

pub async fn with_correlation<F: Future>(value: Correlation, run: F) -> F::Output {
    CONTEXT.scope(child(&value), run).await
}

/// The bounded failure an operation reports; its message is never read.
pub trait Failure {
    fn code(&self) -> Option<&str> {
        None
    }
    fn status(&self) -> Option<u16> {
        None
    }
}

/// A completed result that represents a rejected command (`ok === false`).
pub trait Rejection {
    fn rejected(&self) -> Option<Option<&str>> {
        None
    }
}
impl Rejection for () {}
impl Rejection for Value {
    fn rejected(&self) -> Option<Option<&str>> {
        (self.get("ok") == Some(&Value::Bool(false))).then(|| {
            self.get("errorCode")
                .filter(|v| !v.is_null())
                .or_else(|| self.get("code"))
                .and_then(Value::as_str)
        })
    }
}

fn elapsed(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1_000.
}

pub async fn observe_operation<T, E, F>(
    operation: &str,
    correlation: Correlation,
    run: F,
) -> Result<T, E>
where
    F: Future<Output = Result<T, E>>,
    T: Rejection,
    E: Failure,
{
    with_correlation(correlation, async {
        let started = Instant::now();
        emit("operation.started", operation, Data::default());
        let result = run.await;
        match &result {
            Ok(value) => {
                let mut data = Data::default().measure("durationMs", elapsed(started));
                let event = match value.rejected() {
                    Some(code) => {
                        data.error_code = Some(bounded_error_code(code, "COMMAND_REJECTED").into());
                        "operation.rejected"
                    }
                    None => "operation.completed",
                };
                emit(event, operation, data);
            }
            Err(error) => {
                let mut data = Data::default()
                    .measure("durationMs", elapsed(started))
                    .error(classify(error.code()));
                if let Some(status) = error.status().filter(|s| (100..=599).contains(s)) {
                    data = data.measure("status", f64::from(status));
                }
                emit("operation.failed", operation, data);
            }
        }
        result
    })
    .await
}

pub async fn observe_command<T, E, F>(operation: &str, run: F) -> Result<T, E>
where
    F: Future<Output = Result<T, E>>,
    T: Rejection,
    E: Failure,
{
    let command = current()
        .get("commandId")
        .map_or_else(|| Uuid::new_v4().to_string(), str::to_owned);
    observe_operation(
        operation,
        Correlation::default().with("commandId", command),
        run,
    )
    .await
}

/// Runs a scheduled job; the bounded failure is already recorded, so callers
/// only set a failing exit status and never print the raw error.
pub async fn run_job<E: Failure, F: Future<Output = Result<(), E>>>(
    operation: &str,
    run: F,
) -> bool {
    observe_operation(
        operation,
        Correlation::default().with("jobId", Uuid::new_v4().to_string()),
        run,
    )
    .await
    .is_ok()
}

/// Identity assigned to an observed request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestIdentity {
    pub request_id: String,
    pub correlation_id: String,
}

/// Wraps one HTTP exchange. Only the outermost wrapper assigns identity and
/// emits latency; a nested wrapper runs the handler unchanged.
pub async fn observe_request<R, F>(
    supplied: Option<&str>,
    operation: &str,
    status: impl FnOnce(&R) -> u16,
    handle: F,
) -> (R, Option<RequestIdentity>)
where
    F: Future<Output = R>,
{
    if ACTIVE_REQUEST.try_with(|_| ()).is_ok() {
        return (handle.await, None);
    }
    let request_id = Uuid::new_v4().to_string();
    let correlation_id = supplied
        .filter(|s| valid_id(s))
        .map_or_else(|| request_id.clone(), str::to_owned);
    let scope = Correlation::default()
        .with("requestId", request_id.clone())
        .with("correlationId", correlation_id);
    ACTIVE_REQUEST
        .scope((), async {
            with_correlation(scope, async {
                let started = Instant::now();
                let response = handle.await;
                let code = status(&response);
                let mut data = Data::default()
                    .measure("status", f64::from(code))
                    .measure("durationMs", elapsed(started));
                if code >= 500 {
                    data = data.error("INTERNAL_ERROR");
                }
                emit(
                    if code >= 500 {
                        "request.failed"
                    } else {
                        "request.completed"
                    },
                    operation,
                    data,
                );
                let identity = RequestIdentity {
                    request_id,
                    correlation_id: current()
                        .get("correlationId")
                        .unwrap_or_default()
                        .to_owned(),
                };
                (response, Some(identity))
            })
            .await
        })
        .await
}

/// Streams are consumed after the request returns, often across reconnects.
/// Every poll re-enters the captured correlation; failures emit `run.failed`.
pub struct Correlated<S> {
    inner: Pin<Box<S>>,
    captured: Correlation,
}

pub fn correlate<S>(stream: S, correlation: Correlation) -> Correlated<S> {
    let mut captured = Correlation::default();
    captured.set(
        "correlationId",
        correlation
            .get("runId")
            .map_or_else(|| Uuid::new_v4().to_string(), str::to_owned),
    );
    captured.extend(&current());
    captured.extend(&correlation);
    Correlated {
        inner: Box::pin(stream),
        captured: captured.project(),
    }
}

impl<S, T, E> Stream for Correlated<S>
where
    S: Stream<Item = Result<T, E>>,
    E: Failure,
{
    type Item = Result<T, E>;
    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let scope = child(&self.captured);
        let inner = self.inner.as_mut();
        CONTEXT.sync_scope(scope, || {
            let poll = inner.poll_next(cx);
            if let Poll::Ready(Some(Err(error))) = &poll {
                emit(
                    "run.failed",
                    "agent.run",
                    Data::default().error(classify(error.code())),
                );
            }
            poll
        })
    }
}
