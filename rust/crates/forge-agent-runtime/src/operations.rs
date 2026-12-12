//! Runtime operations channels: health, the operator environment check, the
//! synthetic operator inbox and the runtime half of observability acceptance.
//! The runtime owns no product SQL pool; nothing here touches a database.
use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
    routing::{get, post},
};
use forge_core::operations::Fault;
use forge_core::{
    canonical::javascript_stringify,
    deployment,
    operations::{
        Env, acceptance,
        check::{self, Authority, Reply},
        config,
        peer::{self, Inbound, Outbound, Staging, Transport},
        readiness::{self, Checks, Code},
        telemetry,
    },
};
use serde_json::{Map, Value, json};
use std::sync::Arc;
use url::Url;

pub struct Settings {
    pub env: Env,
    pub transport: Arc<dyn Transport>,
    pub clock: fn() -> i64,
    /// The native runtime's private journal. Readiness checks it when present.
    pub journal: Option<sqlx::PgPool>,
}

impl Settings {
    pub fn new(env: Env) -> Self {
        Self {
            env,
            transport: Arc::new(Http::default()),
            clock: forge_core::operations::time::now_millis,
            journal: None,
        }
    }
    pub fn with_journal(mut self, pool: sqlx::PgPool) -> Self {
        self.journal = Some(pool);
        self
    }
    fn var(&self, key: &str) -> Option<&str> {
        self.env.get(key).map(String::as_str)
    }
}

/// reqwest transport: redirects are returned, never followed; bodies bounded.
pub struct Http(reqwest::Client);
impl Default for Http {
    fn default() -> Self {
        Self(
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("HTTP client"),
        )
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

type Shared = Arc<Settings>;

pub fn router(settings: Settings) -> Router {
    Router::new()
        .route("/health/live", get(live))
        .route("/health/ready", get(ready))
        .route("/eve/v1/health", get(eve_health))
        .route("/internal/environment", get(environment))
        .route("/internal/operations-inbox", post(operations_inbox))
        .route("/internal/observability-check", post(observability_check))
        .with_state(Arc::new(settings))
}

fn header_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let values: Vec<_> = headers
        .get_all(name)
        .iter()
        .map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned())
        .collect();
    (!values.is_empty()).then(|| values.join(", "))
}

fn response(status: u16, body: Option<String>, json: bool) -> Response {
    let mut response = Response::new(body.map_or_else(Body::empty, Body::from));
    *response.status_mut() =
        StatusCode::from_u16(status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE);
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

fn reply(reply: Reply) -> Response {
    response(reply.status, reply.body, true)
}

fn denied() -> Response {
    response(404, None, false)
}

/// `healthResponse`: bounded code only, never a dependency detail.
fn health(code: Option<Code>) -> Response {
    let (status, body) = match code {
        None => (200, json!({"status": "ok", "code": "ALIVE"})),
        Some(code) => (code.status(), code.body()),
    };
    let mut response = response(status, Some(javascript_stringify(&body)), true);
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

async fn live() -> Response {
    health(None)
}

/// The EVE runtime owned no SQL pool. The native runtime owns its private
/// journal, so it is ready only when that database answers and carries
/// exactly this build's journal schema.
pub async fn readiness(env: &Env, journal: Option<&sqlx::PgPool>) -> Code {
    readiness::code(
        Checks {
            configuration: readiness::check(|| async {
                Ok(deployment::validate(env, "runtime").is_ok()
                    && config::inspect(env, "runtime", Default::default()).ready)
            }),
            database: readiness::check(|| async {
                let Some(pool) = journal else { return Ok(true) };
                sqlx::query("SELECT 1")
                    .execute(pool)
                    .await
                    .map(|_| true)
                    .map_err(|_| Fault)
            }),
            schema: readiness::check(|| async {
                let Some(pool) = journal else { return Ok(true) };
                Ok(crate::journal::Store::verify(pool).await.is_ok())
            }),
            ..Default::default()
        },
        readiness::DEFAULT_TIMEOUT,
    )
    .await
}

async fn ready(State(settings): State<Shared>) -> Response {
    health(Some(
        readiness(&settings.env, settings.journal.as_ref()).await,
    ))
}

/// EVE's framework health route, which the staging environment check reads as
/// runtime readiness. EVE answers it unconditionally; the native runtime
/// answers `ready` only when its own readiness does.
async fn eve_health(State(settings): State<Shared>) -> Response {
    let code = readiness(&settings.env, settings.journal.as_ref()).await;
    let body = if code.healthy() {
        json!({"ok": true, "status": "ready", "workflowId": "forge-native-runtime"})
    } else {
        json!({"ok": false, "status": "unavailable"})
    };
    response(code.status(), Some(javascript_stringify(&body)), true)
}

async fn body_text(request: Request) -> Result<String, Fault> {
    let bytes = to_bytes(request.into_body(), 1024 * 1024)
        .await
        .map_err(|_| Fault)?;
    String::from_utf8(bytes.to_vec()).map_err(|_| Fault)
}

async fn probe<F, Fut>(headers: &HeaderMap, authority: Authority<'_>, now: i64, collect: F) -> Reply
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

/// `handleProductionEnvironmentCheck`: never returns the configured origin or
/// credentials; a mismatched origin is never contacted.
pub async fn production_check(
    settings: &Settings,
    headers: &HeaderMap,
    challenge: String,
) -> Result<Value, Fault> {
    let env = &settings.env;
    let configuration = config::assert(env, "runtime", Default::default()).map_err(|_| Fault)?;
    if configuration.environment != "production" {
        return Err(Fault);
    }
    let expected = header_value(headers, "x-forge-expected-app-origin").unwrap_or_default();
    let expected_url = Url::parse(&expected).map_err(|_| Fault)?;
    if expected_url.scheme() != "https"
        || expected_url.origin().ascii_serialization() != expected
        || !expected_url.username().is_empty()
        || expected_url.password().is_some()
    {
        return Err(Fault);
    }
    let origin = Url::parse(settings.var("FORGE_APP_ORIGIN").ok_or(Fault)?).map_err(|_| Fault)?;
    let matches = origin.origin().ascii_serialization() == expected;
    let (mut status, mut reachable) = (Value::Null, false);
    if matches {
        let url = origin.join("/api/auth/get-session").map_err(|_| Fault)?;
        let response = settings
            .transport
            .send(Outbound::new("GET", url, 10_000).header("cache-control", "no-store"))
            .await?;
        status = json!(response.status);
        if response.status == 200 && response.json_content() {
            // No cookie or credentials are sent; no payload is exposed.
            reachable = forge_core::text::trim(&response.text()) == "null";
        }
    }
    Ok(json!({
        "challenge": challenge,
        "deployment": {
            "id": settings.var("VERCEL_DEPLOYMENT_ID"),
            "sourceRevision": settings.var("FORGE_SOURCE_REVISION"),
        },
        "configuration": configuration.to_value(),
        "callback": {"originMatchesExpected": matches, "reachable": reachable, "status": status},
    }))
}

/// Staging: the web app must answer the callback from the reviewed database.
pub async fn staging_check(
    settings: &Settings,
    headers: &HeaderMap,
    challenge: String,
) -> Result<Value, Fault> {
    let env = &settings.env;
    deployment::validate(env, "runtime").map_err(|_| Fault)?;
    let preview = peer::is_preview(env);
    let url = Url::parse(&peer::app_origin(env).ok_or(Fault)?)
        .and_then(|o| o.join("/api/internal/environment"))
        .map_err(|_| Fault)?;
    let request = Outbound::new("GET", url, 15_000)
        .header(
            "authorization",
            header_value(headers, "authorization").unwrap_or_default(),
        )
        .header("x-environment-check-challenge", challenge.as_str());
    let response = peer::send_with_identity(env, &*settings.transport, request).await?;
    if !response.ok() || !response.json_content() {
        return Err(Fault);
    }
    let callback: Value = serde_json::from_slice(&response.body).map_err(|_| Fault)?;
    let (branch, database) = Staging::database(preview);
    let reported = &callback["database"];
    if reported["challenge"] != json!(challenge)
        || reported["branch"] != branch
        || reported["database"] != database
    {
        return Err(Fault);
    }
    Ok(json!({
        "deployment": {
            "id": settings.var("VERCEL_DEPLOYMENT_ID"),
            "sourceRevision": settings.var("FORGE_SOURCE_REVISION").or(settings.var("VERCEL_GIT_COMMIT_SHA")),
        },
        "callback": callback,
    }))
}

async fn environment(State(settings): State<Shared>, request: Request) -> Response {
    let headers = request.headers().clone();
    let authority = Authority::from_env(
        &settings.env,
        "FORGE_ENVIRONMENT_CHECK_TOKEN_SHA256",
        "FORGE_ENVIRONMENT_CHECK_EXPIRES_AT",
    );
    let now = (settings.clock)();
    let staging = settings.var("FORGE_ENVIRONMENT") == Some("staging");
    reply(
        probe(&headers, authority, now, |challenge| async {
            if staging {
                staging_check(&settings, &headers, challenge).await
            } else {
                production_check(&settings, &headers, challenge).await
            }
        })
        .await,
    )
}

/// `receiveOperatorAcceptance`: an isolated synthetic receiver. No model,
/// database or customer side effects; only the non-secret receipt is logged.
async fn operations_inbox(State(settings): State<Shared>, request: Request) -> Response {
    let now = (settings.clock)();
    if !acceptance::staging_gate(
        request.method().as_str(),
        &settings.env,
        "runtime",
        "FORGE_OPERATIONS_CHECK_EXPIRES_AT",
        now,
    ) {
        return denied();
    }
    let headers = request.headers().clone();
    let authority = Authority::from_env(
        &settings.env,
        "FORGE_OPERATIONS_CHECK_TOKEN_SHA256",
        "FORGE_OPERATIONS_CHECK_EXPIRES_AT",
    );
    let settings: &Settings = &settings;
    reply(
        probe(&headers, authority, now, |challenge| async move {
            let body = body_text(request).await?;
            let (receipt, reply) =
                acceptance::receive_operator_alert(&body, &settings.env, &challenge)?;
            println!("{}", javascript_stringify(&receipt));
            Ok(reply)
        })
        .await,
    )
}

/// Runtime half of observability acceptance: fail one synthetic worker run
/// inside the caller's correlation and report only the bounded outcome.
async fn observability_check(State(settings): State<Shared>, request: Request) -> Response {
    let now = (settings.clock)();
    if !acceptance::staging_gate(
        request.method().as_str(),
        &settings.env,
        "runtime",
        "FORGE_OBSERVABILITY_CHECK_EXPIRES_AT",
        now,
    ) {
        return denied();
    }
    let headers = request.headers().clone();
    let supplied = header_value(&headers, "x-correlation-id")
        .or_else(|| header_value(&headers, "x-request-id"));
    let settings: &Settings = &settings;
    let (result, identity) = telemetry::observe_request(
        supplied.as_deref(),
        "runtime.issue-worker",
        |reply: &Reply| reply.status,
        async {
            let authority = Authority::from_env(
                &settings.env,
                "FORGE_OBSERVABILITY_CHECK_TOKEN_SHA256",
                "FORGE_OBSERVABILITY_CHECK_EXPIRES_AT",
            );
            probe(&headers, authority, now, |challenge| async move {
                deployment::validate(&settings.env, "runtime").map_err(|_| Fault)?;
                let text = body_text(request).await?;
                if text.encode_utf16().count() > 1024 {
                    return Err(Fault);
                }
                let envelope =
                    acceptance::envelope(&serde_json::from_str(&text).map_err(|_| Fault)?)?;
                let worker = acceptance::fail_synthetic_issue_write(envelope).await;
                let mut reply = Map::new();
                reply.insert("challenge".into(), json!(challenge));
                if let Value::Object(identity) = acceptance::env_identity(&settings.env) {
                    reply.extend(identity);
                }
                if let Value::Object(worker) = worker {
                    reply.extend(worker);
                }
                Ok(Value::Object(reply))
            })
            .await
        },
    )
    .await;
    let mut response = reply(result);
    if let Some(identity) = identity {
        for (name, value) in [
            ("x-request-id", identity.request_id),
            ("x-correlation-id", identity.correlation_id),
        ] {
            if let Ok(value) = HeaderValue::from_str(&value) {
                response.headers_mut().insert(name, value);
            }
        }
    }
    response
}
