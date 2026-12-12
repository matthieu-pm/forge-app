//! `/api/internal/operations-monitor`: readiness, collection, evaluation and
//! once-only operator delivery through SQL receipts.
use super::{Settings, json_response, no_store};
use crate::state::AppState;
use axum::{
    extract::{Request, State},
    http::{Method, StatusCode},
    response::Response,
};
use forge_core::operations::Fault;
use forge_core::operations::{
    Env, config,
    monitor::{self, Delivery, Finding},
    peer::{self, Outbound, Staging, Transport},
    readiness::{self, Checks, Code},
    telemetry,
};
use forge_store::operations::MonitorStore;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use url::Url;
use uuid::Uuid;

/// Alert receipts. Implemented by the SQL store; tests may substitute one.
#[async_trait::async_trait]
pub trait Receipts: Send + Sync {
    async fn claim(&self, id: &str) -> Result<Option<Uuid>, Fault>;
    async fn acknowledge(&self, id: &str, lease: Uuid) -> Result<(), Fault>;
    async fn release(&self, id: &str, lease: Uuid) -> Result<(), Fault>;
}

#[async_trait::async_trait]
impl Receipts for MonitorStore {
    async fn claim(&self, id: &str) -> Result<Option<Uuid>, Fault> {
        MonitorStore::claim(self, id).await.map_err(|_| Fault)
    }
    async fn acknowledge(&self, id: &str, lease: Uuid) -> Result<(), Fault> {
        MonitorStore::acknowledge(self, id, lease)
            .await
            .map_err(|_| Fault)
    }
    async fn release(&self, id: &str, lease: Uuid) -> Result<(), Fault> {
        MonitorStore::release(self, id, lease)
            .await
            .map_err(|_| Fault)
    }
}

/// `deliverAlert`. `staged` selects the staging peer fetch (OIDC identity,
/// peer-origin fence); otherwise the alert goes out on the plain transport.
pub async fn deliver(
    alert: &Value,
    env: &Env,
    transport: &dyn Transport,
    staged: bool,
) -> Result<(), Fault> {
    let url = monitor::destination(env).map_err(|_| Fault)?;
    let token = env
        .get("FORGE_OPERATIONS_WEBHOOK_TOKEN")
        .map(String::as_str)
        .unwrap_or("undefined");
    let request = Outbound::new("POST", url, 10_000)
        .header("authorization", format!("Bearer {token}"))
        .header("idempotency-key", alert["id"].as_str().unwrap_or_default())
        .json(alert);
    let response = if staged {
        peer::send_with_identity(env, transport, request).await?
    } else {
        transport.send(request).await?
    };
    if response.ok() { Ok(()) } else { Err(Fault) }
}

/// `monitor.server.ts` fetcher choice: staging alerts addressed to the
/// reviewed runtime origin carry the staging service identity.
pub fn staged(env: &Env) -> bool {
    env.get("FORGE_ENVIRONMENT").is_some_and(|e| e == "staging")
        && monitor::destination(env)
            .is_ok_and(|url| url.origin().ascii_serialization() == Staging::runtime_origin())
}

/// Claims, delivers and acknowledges each finding. A failed delivery or a
/// lost lease releases the claim so a later run can retry the same episode.
pub async fn dispatch(
    findings: &[Finding],
    receipts: &dyn Receipts,
    env: &Env,
    transport: &dyn Transport,
    staged: bool,
) -> Result<Delivery, Fault> {
    let mut delivery = Delivery::default();
    for finding in findings {
        let alert = monitor::envelope(
            finding,
            &monitor::environment(env),
            env.get("FORGE_SOURCE_REVISION").map(String::as_str),
        )
        .map_err(|_| Fault)?;
        let id = alert["id"].as_str().unwrap_or_default().to_owned();
        let Some(lease) = receipts.claim(&id).await? else {
            delivery.suppressed += 1;
            continue;
        };
        let sent = match deliver(&alert, env, transport, staged).await {
            Ok(()) => receipts.acknowledge(&id, lease).await,
            Err(Fault) => Err(Fault),
        };
        if sent.is_ok() {
            delivery.delivered += 1;
        } else {
            receipts.release(&id, lease).await?;
            delivery.failed += 1;
        }
    }
    Ok(delivery)
}

/// `runMonitor`: configuration is validated before any query or lease.
pub async fn run(
    store: &MonitorStore,
    env: &Env,
    now: i64,
    transport: &dyn Transport,
    staged: bool,
) -> Result<Value, Fault> {
    let started = std::time::Instant::now();
    monitor::destination(env).map_err(|_| Fault)?;
    let jobs = monitor::monitored_jobs(env).map_err(|_| Fault)?;
    let (heartbeats, mut samples) =
        tokio::try_join!(store.heartbeats(), store.samples(now as f64)).map_err(|_| Fault)?;
    // FOR-33: the enabled outbox supplies its own age sample and pages dead or
    // reconciliation-required deliveries through the same receipts.
    let outbox = if env.get("FORGE_MONITOR_OUTBOX").is_some_and(|v| v == "true") {
        Some(store.outbox_health(now as f64).await.map_err(|_| Fault)?)
    } else {
        None
    };
    if let Some((sample, _)) = &outbox {
        samples.retain(|s| s.key != "outbox-age");
        samples.insert(0, sample.clone());
    }
    let required = monitor::required_signals(env);
    let mut findings = monitor::evaluate(&monitor::Input {
        now: now as f64 + started.elapsed().as_secs_f64() * 1_000.,
        jobs: &jobs,
        heartbeats: &heartbeats,
        samples: &samples,
        required_signals: &required,
    });
    if let Some((_, outbox)) = outbox {
        findings.extend(outbox);
    }
    let delivery = dispatch(&findings, store, env, transport, staged).await?;
    Ok(monitor::outcome(findings.len(), delivery))
}

/// `checkWebReadiness`, plus the Rust host's own private schema: when native
/// agent delivery is composed, `forge_hosted` must verify too, under the same
/// `SCHEMA_NOT_READY` boundary.
pub(crate) async fn web_readiness(
    settings: &Settings,
    pool: Option<&sqlx::PgPool>,
    agents: Option<&crate::agents::Settings>,
) -> Code {
    let env = &settings.env;
    let mut checks = Checks {
        configuration: readiness::check(|| async {
            Ok(forge_core::deployment::validate(env, "web").is_ok()
                && config::inspect(env, "app", Default::default()).ready)
        }),
        database: readiness::check(|| async {
            let pool = pool.ok_or(Fault)?;
            tokio::time::timeout(
                super::DATABASE_TIMEOUT,
                sqlx::query("SELECT 1").execute(pool),
            )
            .await
            .map_err(|_| Fault)?
            .map(|_| true)
            .map_err(|_| Fault)
        }),
        schema: readiness::check(|| async {
            let pool = pool.ok_or(Fault)?;
            Ok(MonitorStore::new(pool.clone()).schema_ready().await
                && match agents {
                    Some(agents) => agents.verify_hosted_schema().await.is_ok(),
                    None => true,
                })
        }),
        ..Default::default()
    };
    let var = |k: &str| env.get(k).map(String::as_str);
    if !readiness::disabled(var("FORGE_FEATURE_AGENT_UI"))
        && !readiness::disabled(var("FORGE_FEATURE_AGENT_EVE_RUNTIME"))
    {
        checks.runtime = readiness::check(|| async {
            let origin = runtime_origin(env).ok_or(Fault)?;
            let url = Url::parse(&origin)
                .and_then(|o| o.join("/health/ready"))
                .map_err(|_| Fault)?;
            let response = peer::send_with_identity(
                env,
                &*settings.transport,
                Outbound::new("GET", url, 4_000),
            )
            .await?;
            if !response.ok() || !response.json_content() {
                return Ok(false);
            }
            let value: Value = serde_json::from_slice(&response.body).map_err(|_| Fault)?;
            Ok(value["code"] == "READY" && value["status"] == "ok")
        });
    }
    if config::file_storage(env).0 == "vercel-private" {
        checks.storage = readiness::check(|| async {
            let storage = match &settings.storage {
                Some(storage) => storage.clone(),
                None => crate::files::storage::Storage::from_config(env).map_err(|_| Fault)?,
            };
            storage.probe().await.map(|_| true).map_err(|_| Fault)
        });
    }
    readiness::code(checks, readiness::DEFAULT_TIMEOUT).await
}

/// The native transport serves runs from the Rust runtime, so readiness probes
/// that runtime rather than the EVE deployment.
fn runtime_origin(env: &Env) -> Option<String> {
    if !peer::is_preview(env)
        && env.get("FORGE_RUST_AGENT_TRANSPORT").map(String::as_str) == Some("native")
    {
        return env
            .get("FORGE_NATIVE_AGENT_RUNTIME_URL")
            .filter(|v| !v.is_empty())
            .cloned();
    }
    peer::runtime_origin(env)
}

fn fallback(code: &str, signal: &str, now: i64) -> Finding {
    Finding::new(code, signal, "page", Some(monitor::hourly(now)), None, None)
}

/// `runWebMonitor`.
pub async fn run_web(
    settings: &Settings,
    pool: Option<&sqlx::PgPool>,
    agents: Option<&crate::agents::Settings>,
) -> Result<Value, Fault> {
    let env = &settings.env;
    monitor::destination(env).map_err(|_| Fault)?;
    let transport = &*settings.transport;
    let staged = staged(env);
    let environment = monitor::environment(env);
    let revision = env.get("FORGE_SOURCE_REVISION").map(String::as_str);
    let code = web_readiness(settings, pool, agents).await;
    if code != Code::Ready {
        // Database/schema failure must still reach the operator. The receiver
        // deduplicates this hourly fallback while SQL receipts are unavailable.
        let alert = monitor::envelope(
            &fallback("READINESS_FAILED", code.as_str(), settings.now()),
            &environment,
            revision,
        )
        .map_err(|_| Fault)?;
        deliver(&alert, env, transport, staged).await?;
        return Ok(monitor::result(
            "unhealthy",
            1,
            Delivery {
                delivered: 1,
                ..Default::default()
            },
        ));
    }
    let Some(pool) = pool else { return Err(Fault) };
    let store = MonitorStore::new(pool.clone());
    let result = match run(&store, env, settings.now(), transport, staged).await {
        Ok(result) => result,
        Err(Fault) => {
            let finding = fallback("SIGNAL_MISSING", "operational-collector", settings.now());
            let alert = monitor::envelope(&finding, &environment, revision).map_err(|_| Fault)?;
            deliver(&alert, env, transport, staged).await?;
            return Ok(monitor::result(
                "collector-failed",
                1,
                Delivery {
                    delivered: 1,
                    suppressed: 0,
                    failed: 1,
                },
            ));
        }
    };
    telemetry::emit(
        "job.health",
        "operations.monitor",
        telemetry::Data::default()
            .measure("count", result["delivered"].as_f64().unwrap_or(0.))
            .measure("failures", result["failed"].as_f64().unwrap_or(0.)),
    );
    Ok(result)
}

/// Cron authority: enabled flag, a 32+ character secret and an exact bearer.
pub fn authorized(method: &Method, authorization: Option<&str>, env: &Env) -> bool {
    let secret = env.get("CRON_SECRET").map(String::as_str).unwrap_or("");
    method == Method::GET
        && env
            .get("FORGE_OPERATIONS_MONITOR_ENABLED")
            .is_some_and(|v| v == "true")
        && secret.encode_utf16().count() >= 32
        && bool::from(
            Sha256::digest(authorization.unwrap_or("").as_bytes())
                .ct_eq(&Sha256::digest(format!("Bearer {secret}").as_bytes())),
        )
}

pub async fn handle<F, Fut>(
    method: &Method,
    authorization: Option<&str>,
    env: &Env,
    run: F,
) -> Response
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<Value, Fault>>,
{
    if !authorized(method, authorization, env) {
        return no_store(StatusCode::NOT_FOUND, None, false);
    }
    match run().await {
        Ok(result) => {
            let failed = result["failed"].as_u64().unwrap_or(0) > 0;
            json_response(
                if failed {
                    StatusCode::SERVICE_UNAVAILABLE
                } else {
                    StatusCode::OK
                },
                &result,
            )
        }
        Err(Fault) => json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"status": "monitor-failed", "code": "MONITOR_FAILED"}),
        ),
    }
}

pub async fn route(State(state): State<AppState>, request: Request) -> Response {
    let Some(settings) = super::settings(&state) else {
        return no_store(StatusCode::NOT_FOUND, None, false);
    };
    let authorization = super::header_value(request.headers(), "authorization");
    let pool = state.pool.as_ref().map(|db| db.pool().clone());
    handle(
        request.method(),
        authorization.as_deref(),
        &settings.env,
        || async { run_web(&settings, pool.as_ref(), state.agents.as_deref()).await },
    )
    .await
}
