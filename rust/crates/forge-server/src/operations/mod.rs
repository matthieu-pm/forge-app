//! Internal operations routes: the FOR-24 monitor, operator diagnostics and
//! staging acceptance probes. Every probe denies before it constructs a
//! database, storage or provider client, and no error text reaches a body.
mod diagnostics;
pub mod monitor;
pub mod recovery;
mod rehearsal;

use crate::state::AppState;
use axum::{
    body::Body,
    extract::Request,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
};
use forge_core::operations::Fault;
use forge_core::operations::{
    Env,
    check::{self, Reply},
    peer::{Inbound, Outbound, Transport},
};
use serde_json::Value;
use std::{sync::Arc, time::Duration};

pub use diagnostics::{environment, observability_check, operations_check, storage};
pub use monitor::route as operations_monitor;
pub use recovery::route as recovery_key_export;
pub use rehearsal::route as database_release_rehearsal;

/// Isolated identity accepted by the rehearsal fence: `(database, branch)`.
pub type Identity = (String, String);

pub struct Settings {
    /// The process environment snapshot read by the reference at request time.
    pub env: Env,
    pub transport: Arc<dyn Transport>,
    pub clock: fn() -> i64,
    /// Overrides the reviewed staging identity for disposable rehearsal
    /// databases. Production composition always uses the staging target.
    pub rehearsal_identity: Option<Identity>,
    pub storage: Option<crate::files::storage::Storage>,
}

impl Settings {
    pub fn new(env: Env) -> Self {
        Self {
            env,
            transport: Arc::new(Http::new()),
            clock: forge_core::operations::time::now_millis,
            rehearsal_identity: None,
            storage: None,
        }
    }
    pub fn var(&self, key: &str) -> Option<&str> {
        self.env.get(key).map(String::as_str)
    }
    pub fn now(&self) -> i64 {
        (self.clock)()
    }
}

/// reqwest transport that never follows redirects and bounds response bodies.
pub struct Http(reqwest::Client);
impl Http {
    pub fn new() -> Self {
        Self(
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("HTTP client"),
        )
    }
}
impl Default for Http {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait]
impl Transport for Http {
    async fn send(&self, request: Outbound) -> Result<Inbound, Fault> {
        let method = reqwest::Method::from_bytes(request.method.as_bytes()).map_err(|_| Fault)?;
        let mut builder = self.0.request(method, request.url).timeout(request.timeout);
        for (name, value) in request.headers {
            builder = builder.header(name, value);
        }
        if let Some(body) = request.body {
            builder = builder.body(body);
        }
        let mut response = builder.send().await.map_err(|_| Fault)?;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| Fault)? {
            if body.len() + chunk.len() > 1024 * 1024 {
                return Err(Fault);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(Inbound {
            status,
            content_type,
            body,
        })
    }
}

/// Fetch `Headers.get`: repeated values joined by `", "`.
pub(crate) fn header_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let values: Vec<_> = headers
        .get_all(name)
        .iter()
        .map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned())
        .collect();
    (!values.is_empty()).then(|| values.join(", "))
}

pub(crate) fn no_store(status: StatusCode, body: Option<String>, json: bool) -> Response {
    let mut response = Response::new(body.map_or_else(Body::empty, Body::from));
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if json {
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
    }
    response
}

/// Operator-check responses always carry JSON/no-store headers, even on 404.
pub(crate) fn reply(reply: Reply) -> Response {
    no_store(
        StatusCode::from_u16(reply.status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
        reply.body,
        true,
    )
}

/// Bare `404` used by outer staging gates (`cache-control` only).
pub(crate) fn denied() -> Response {
    no_store(StatusCode::NOT_FOUND, None, false)
}

pub(crate) fn settings(state: &AppState) -> Option<Arc<Settings>> {
    state.operations.clone()
}

/// Authorizes with `authority`, then runs `collect` with the challenge.
pub(crate) async fn probe<F, Fut>(
    headers: &HeaderMap,
    authority: check::Authority<'_>,
    now: i64,
    collect: F,
) -> Reply
where
    F: FnOnce(String) -> Fut,
    Fut: Future<Output = Result<Value, Fault>>,
{
    let authorization = header_value(headers, "authorization");
    let challenge = header_value(headers, "x-environment-check-challenge");
    check::handle(
        authorization.as_deref(),
        challenge.as_deref(),
        authority,
        now,
        collect,
    )
    .await
}

pub(crate) async fn body_text(request: Request, limit: usize) -> Result<String, Fault> {
    let bytes = axum::body::to_bytes(request.into_body(), limit)
        .await
        .map_err(|_| Fault)?;
    String::from_utf8(bytes.to_vec()).map_err(|_| Fault)
}

pub(crate) fn json_response(status: StatusCode, value: &Value) -> Response {
    no_store(
        status,
        Some(forge_core::canonical::javascript_stringify(value)),
        true,
    )
}

pub(crate) const DATABASE_TIMEOUT: Duration = Duration::from_secs(4);
