//! Operations monitor, alert receipts and internal diagnostics. Mirrors
//! `monitor.test.ts`, `monitor.postgres.test.ts`, `environment-check.test.ts`,
//! `storage-check.server.test.ts`, `key-capsule.server.test.ts`,
//! `database-release-rehearsal*.test.ts` and `health-acceptance.test.ts`.
//! Every database is the disposable local cluster; every outbound request goes
//! to a loopback listener or an in-memory transport. Key material is generated
//! per run and never printed.
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderMap, Method, Request, StatusCode},
};
use base64::Engine;
use forge_core::operations::Fault;
use forge_core::operations::{
    Env, monitor as policy,
    peer::{Inbound, Outbound, Transport},
    readiness, telemetry, time,
};
use forge_server::{
    operations::{
        self, Http, Settings,
        monitor::{self, Receipts},
    },
    state::{AppState, AuthSettings},
};
use forge_store::operations::MonitorStore;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::sync::{
    Arc, LazyLock, Mutex,
    atomic::{AtomicU16, Ordering},
};
use tower::ServiceExt;
use uuid::Uuid;

const TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const CHALLENGE: &str = "11111111111111111111111111111111";
const REVISION: &str = "0123456789abcdef0123456789abcdef01234567";

static POLICY: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../forge-core/data/deployment-policy.json")).unwrap()
});
static REFERENCE: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../forge-core/data/operations-reference.json"
    ))
    .unwrap()
});
fn staging(key: &str) -> String {
    POLICY["staging"][key].as_str().unwrap().to_owned()
}
fn digest(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}
fn env(pairs: &[(&str, &str)]) -> Env {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}
fn clock() -> i64 {
    time::now_millis()
}

// ---- transports ---------------------------------------------------------

type Responder = Box<dyn Fn(&Outbound) -> Result<Inbound, Fault> + Send + Sync>;
struct Fake {
    sent: Mutex<Vec<Outbound>>,
    respond: Responder,
}
impl Fake {
    fn new(
        respond: impl Fn(&Outbound) -> Result<Inbound, Fault> + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            sent: Mutex::default(),
            respond: Box::new(respond),
        })
    }
    fn sent(&self) -> Vec<Outbound> {
        self.sent.lock().unwrap().clone()
    }
}
#[async_trait::async_trait]
impl Transport for Fake {
    async fn send(&self, request: Outbound) -> Result<Inbound, Fault> {
        self.sent.lock().unwrap().push(request.clone());
        (self.respond)(&request)
    }
}
fn header<'a>(request: &'a Outbound, name: &str) -> Option<&'a str> {
    request
        .headers
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.as_str())
}

/// Delivers peer requests to another in-process router on its own task, as a
/// separate deployment would receive them (no shared telemetry scope).
struct Loopback {
    router: Router,
    origin: String,
    sent: Mutex<Vec<Outbound>>,
}
#[async_trait::async_trait]
impl Transport for Loopback {
    async fn send(&self, outbound: Outbound) -> Result<Inbound, Fault> {
        self.sent.lock().unwrap().push(outbound.clone());
        if outbound.url.origin().ascii_serialization() != self.origin {
            return Err(Fault);
        }
        let mut request = Request::builder()
            .method(outbound.method)
            .uri(outbound.url.path());
        for (name, value) in &outbound.headers {
            request = request.header(name, value);
        }
        let request = request
            .body(Body::from(outbound.body.unwrap_or_default()))
            .unwrap();
        let response = tokio::spawn(self.router.clone().oneshot(request))
            .await
            .unwrap()
            .unwrap();
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .map(|v| v.to_str().unwrap().to_owned());
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec();
        Ok(Inbound {
            status,
            content_type,
            body,
        })
    }
}

/// A real HTTP operator inbox on loopback.
struct Inbox {
    url: String,
    status: Arc<AtomicU16>,
    received: Arc<Mutex<Vec<(HeaderMap, Value)>>>,
}
async fn inbox() -> Inbox {
    let status = Arc::new(AtomicU16::new(204));
    let received: Arc<Mutex<Vec<(HeaderMap, Value)>>> = Arc::default();
    let (reply, log) = (status.clone(), received.clone());
    let app = Router::new().route(
        "/{*path}",
        axum::routing::any(move |headers: HeaderMap, body: String| {
            let (reply, log) = (reply.clone(), log.clone());
            async move {
                log.lock()
                    .unwrap()
                    .push((headers, serde_json::from_str(&body).unwrap_or(Value::Null)));
                let status = StatusCode::from_u16(reply.load(Ordering::SeqCst)).unwrap();
                let mut response = axum::response::Response::new(Body::empty());
                *response.status_mut() = status;
                if status.is_redirection() {
                    response
                        .headers_mut()
                        .insert("location", "http://127.0.0.1:1/elsewhere".parse().unwrap());
                }
                response
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/alerts", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Inbox {
        url,
        status,
        received,
    }
}

// ---- routing helpers ----------------------------------------------------

fn settings(env: Env, transport: Arc<dyn Transport>) -> Settings {
    let mut settings = Settings::new(env);
    settings.transport = transport;
    settings.clock = clock;
    settings
}
fn state(pool: Option<&PgPool>, settings: Settings) -> AppState {
    match pool {
        Some(pool) => AppState::configured(
            pool.clone(),
            AuthSettings::new(
                "operations-fixture-secret-at-least-32-bytes".into(),
                "http://localhost:3100",
            )
            .unwrap(),
            None,
        ),
        None => AppState::default(),
    }
    .with_operations(settings)
}
async fn call(state: AppState, request: Request<Body>) -> (StatusCode, HeaderMap, String) {
    let response = forge_server::router_with_state(state)
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, headers, String::from_utf8(body.to_vec()).unwrap())
}
fn probe(method: Method, uri: &str, token: &str, body: Body) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .header("x-environment-check-challenge", CHALLENGE)
        .body(body)
        .unwrap()
}
const FAILED: &str = r#"{"error":"Environment check failed"}"#;

async fn database(variable: &str) -> PgPool {
    let url = std::env::var(variable).expect("Run the disposable milestone gate");
    PgPoolOptions::new()
        .max_connections(8)
        .connect(&url)
        .await
        .unwrap()
}

// ---- monitor authority and delivery (no database) ------------------------

#[tokio::test]
async fn monitor_requests_are_denied_before_initialization_and_failures_are_redacted() {
    let secret = "x".repeat(43);
    for enabled in [None, Some("false"), Some("true")] {
        for length in [31, 43] {
            for method in [Method::GET, Method::POST, Method::HEAD] {
                for authorization in [
                    None,
                    Some("Bearer wrong".to_owned()),
                    Some(format!("Bearer {}", &secret[..length])),
                ] {
                    let mut configuration = env(&[("CRON_SECRET", &secret[..length])]);
                    if let Some(enabled) = enabled {
                        configuration
                            .insert("FORGE_OPERATIONS_MONITOR_ENABLED".into(), enabled.into());
                    }
                    let valid = enabled == Some("true")
                        && length == 43
                        && method == Method::GET
                        && authorization == Some(format!("Bearer {secret}"));
                    let response = monitor::handle(&method, authorization.as_deref(), &configuration, || async {
                        assert!(valid, "a denied monitor request reached initialization");
                        Ok(json!({"status": "healthy", "findings": 0, "delivered": 0, "suppressed": 0, "failed": 0}))
                    })
                    .await;
                    assert_eq!(
                        response.status(),
                        if valid {
                            StatusCode::OK
                        } else {
                            StatusCode::NOT_FOUND
                        }
                    );
                    assert_eq!(response.headers()["cache-control"], "no-store");
                }
            }
        }
    }
    let configuration = env(&[
        ("CRON_SECRET", &secret),
        ("FORGE_OPERATIONS_MONITOR_ENABLED", "true"),
    ]);
    let authorization = format!("Bearer {secret}");
    let response = monitor::handle(
        &Method::GET,
        Some(&authorization),
        &configuration,
        || async { Err(Fault) },
    )
    .await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(
        &body[..],
        br#"{"status":"monitor-failed","code":"MONITOR_FAILED"}"#
    );
    let response = monitor::handle(&Method::GET, Some(&authorization), &configuration, || async {
        Ok(json!({"status": "delivery-failed", "findings": 1, "delivered": 0, "suppressed": 0, "failed": 1}))
    })
    .await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);

    // The routed handler denies anonymous and disabled requests before any
    // database or transport exists, and only GET is registered.
    let fake = Fake::new(|_| unreachable!("denied monitor reached delivery"));
    for configuration in [Env::new(), configuration.clone()] {
        let (status, headers, body) = call(
            state(None, settings(configuration, fake.clone())),
            Request::get("/api/internal/operations-monitor")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(headers["cache-control"], "no-store");
        assert_eq!(body, "");
    }
    let (status, _, _) = call(
        state(None, settings(configuration, fake.clone())),
        Request::post("/api/internal/operations-monitor")
            .header("authorization", authorization)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert!(fake.sent().is_empty());
}

fn stale_finding() -> policy::Finding {
    let now = clock() as f64;
    let findings = policy::evaluate(&policy::Input {
        now,
        jobs: &["agent.retention".to_owned()],
        heartbeats: &[policy::Heartbeat {
            key: "agent.retention".into(),
            completed_at: Some(now - 3_601_000.),
            failed_at: None,
        }],
        samples: &[],
        required_signals: &[],
    });
    assert_eq!(findings.len(), 1);
    findings[0].clone()
}

#[derive(Default)]
struct Ledger {
    claim: Option<Uuid>,
    calls: Mutex<Vec<&'static str>>,
}
#[async_trait::async_trait]
impl Receipts for Ledger {
    async fn claim(&self, _: &str) -> Result<Option<Uuid>, Fault> {
        self.calls.lock().unwrap().push("claim");
        Ok(self.claim)
    }
    async fn acknowledge(&self, _: &str, _: Uuid) -> Result<(), Fault> {
        self.calls.lock().unwrap().push("acknowledge");
        Ok(())
    }
    async fn release(&self, _: &str, _: Uuid) -> Result<(), Fault> {
        self.calls.lock().unwrap().push("release");
        Ok(())
    }
}

#[tokio::test]
async fn operator_delivery_reaches_a_real_inbox_and_refuses_redirects_or_failures() {
    let inbox = inbox().await;
    let configuration = env(&[
        ("FORGE_ENVIRONMENT", "development"),
        ("FORGE_OPERATIONS_WEBHOOK_URL", &inbox.url),
        ("FORGE_OPERATIONS_WEBHOOK_TOKEN", &"x".repeat(43)),
    ]);
    let alert = policy::envelope(&stale_finding(), "development", None).unwrap();
    monitor::deliver(&alert, &configuration, &Http::new(), false)
        .await
        .unwrap();
    {
        let received = inbox.received.lock().unwrap();
        assert_eq!(received.len(), 1);
        let (headers, body) = &received[0];
        assert_eq!(
            forge_core::canonical::javascript_stringify(body),
            forge_core::canonical::javascript_stringify(&alert)
        );
        assert_eq!(body["code"], "SWEEP_STALE");
        assert_eq!(body["severity"], "page");
        assert_eq!(body["runbookUrl"], policy::RUNBOOK_URL);
        assert_eq!(body["objectiveVersion"], 1);
        assert_eq!(headers["idempotency-key"], alert["id"].as_str().unwrap());
        assert_eq!(
            headers["authorization"],
            format!("Bearer {}", "x".repeat(43))
        );
        assert_eq!(headers["content-type"], "application/json");
    }
    for status in [302, 500] {
        inbox.status.store(status, Ordering::SeqCst);
        assert!(
            monitor::deliver(&alert, &configuration, &Http::new(), false)
                .await
                .is_err()
        );
    }
    // The redirect target was never contacted.
    assert_eq!(inbox.received.lock().unwrap().len(), 3);
    for url in [
        "https://user:secret@alerts.test",
        "https://alerts.test/?secret=private",
        "http://alerts.test/",
        "http://127.0.0.1/",
    ] {
        let mut production = configuration.clone();
        production.insert("NODE_ENV".into(), "production".into());
        production.insert("FORGE_OPERATIONS_WEBHOOK_URL".into(), url.into());
        assert!(policy::destination(&production).is_err(), "{url}");
    }

    // A failed delivery is released, never acknowledged, and retryable.
    let failing = Fake::new(|_| Err(Fault));
    let ledger = Ledger {
        claim: Some(Uuid::new_v4()),
        ..Default::default()
    };
    let result = monitor::dispatch(
        &[stale_finding()],
        &ledger,
        &configuration,
        &*failing,
        false,
    )
    .await
    .unwrap();
    assert_eq!(
        result,
        policy::Delivery {
            delivered: 0,
            suppressed: 0,
            failed: 1
        }
    );
    assert_eq!(*ledger.calls.lock().unwrap(), ["claim", "release"]);
    // An already claimed or delivered episode is suppressed without a request.
    let quiet = Fake::new(|_| unreachable!("suppressed finding was delivered"));
    let ledger = Ledger::default();
    let result = monitor::dispatch(&[stale_finding()], &ledger, &configuration, &*quiet, false)
        .await
        .unwrap();
    assert_eq!(
        result,
        policy::Delivery {
            delivered: 0,
            suppressed: 1,
            failed: 0
        }
    );

    // Configuration is validated before any operational query.
    let lazy = PgPoolOptions::new()
        .connect_lazy("postgresql://nobody@127.0.0.1:1/none")
        .unwrap();
    let store = MonitorStore::new(lazy.clone());
    assert!(
        monitor::run(&store, &Env::new(), clock(), &*quiet, false)
            .await
            .is_err()
    );
    assert_eq!(lazy.size(), 0);
}

// ---- isolated PostgreSQL readiness and receipts --------------------------

#[tokio::test]
async fn isolated_postgres_readiness_receipts_and_concurrent_delivery() {
    let url =
        std::env::var("FORGE_RUST_TEST_DATABASE_URL").expect("Run the disposable milestone gate");
    let namespace = format!("for30_{}", Uuid::new_v4().simple());
    let admin = PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await
        .unwrap();
    sqlx::query(&format!("CREATE SCHEMA {namespace}"))
        .execute(&admin)
        .await
        .unwrap();
    let options: sqlx::postgres::PgConnectOptions = url.parse().unwrap();
    let options = options.options([
        ("search_path", format!("{namespace},public")),
        ("statement_timeout", "5s".into()),
    ]);
    let pool = PgPoolOptions::new()
        .max_connections(4)
        .connect_with(options)
        .await
        .unwrap();
    // Rehearse this feature's DDL, not an unrelated future migration.
    for statement in include_str!("../../../../apps/forge/drizzle/0039_absent_blade.sql")
        .split("--> statement-breakpoint")
    {
        if !statement.trim().is_empty() {
            sqlx::query(statement).execute(&pool).await.unwrap();
        }
    }
    for statement in [
        format!(
            "CREATE TABLE {namespace}.__drizzle_migrations(id serial,hash text,created_at bigint)"
        ),
        format!(
            "CREATE TABLE {namespace}.business_workflow_runs(created_at timestamptz DEFAULT now(),state text,workspace_id text)"
        ),
        format!(
            "CREATE TABLE {namespace}.business_workflow_effects(created_at timestamptz DEFAULT now(),state text,effect_key text)"
        ),
        format!("CREATE TABLE {namespace}.call_connections(sync_lease_at timestamptz)"),
        format!("CREATE TABLE {namespace}.calls(summary_lease_at timestamptz)"),
    ] {
        sqlx::query(&statement).execute(&pool).await.unwrap();
    }
    let store = MonitorStore::isolated(pool.clone(), &namespace).unwrap();
    let second = MonitorStore::isolated(pool.clone(), &namespace).unwrap();

    // AC-01: an actually missing journal is 503 SCHEMA_NOT_READY until the
    // exact receipts exist; removing the newest one fails readiness again.
    fn checks(store: &MonitorStore) -> readiness::Checks<'_> {
        readiness::Checks {
            configuration: readiness::check(|| async { Ok(true) }),
            database: readiness::check(|| async {
                sqlx::query("SELECT 1")
                    .execute(store.pool())
                    .await
                    .map(|_| true)
                    .map_err(|_| Fault)
            }),
            schema: readiness::check(|| async { Ok(store.schema_ready().await) }),
            ..Default::default()
        }
    }
    let code = readiness::code(checks(&store), readiness::DEFAULT_TIMEOUT).await;
    assert_eq!(
        (code.status(), code.body()),
        (503, json!({"status":"unhealthy","code":"SCHEMA_NOT_READY"}))
    );
    for row in readiness::manifest() {
        sqlx::query(&format!(
            "INSERT INTO {namespace}.__drizzle_migrations(hash,created_at) VALUES($1,$2)"
        ))
        .bind(&row.hash)
        .bind(row.created_at)
        .execute(&pool)
        .await
        .unwrap();
    }
    assert_eq!(
        readiness::code(checks(&store), readiness::DEFAULT_TIMEOUT)
            .await
            .status(),
        200
    );
    sqlx::query(&format!(
        "DELETE FROM {namespace}.__drizzle_migrations WHERE created_at=$1"
    ))
    .bind(readiness::manifest().last().unwrap().created_at)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        readiness::code(checks(&store), readiness::DEFAULT_TIMEOUT).await,
        readiness::Code::SchemaNotReady
    );

    // Successful completions are recorded; a failure preserves their age.
    store.heartbeat("agent.retention", true).await.unwrap();
    let completed = store.heartbeats().await.unwrap()[0].completed_at;
    store.heartbeat("agent.retention", false).await.unwrap();
    let heartbeat = &store.heartbeats().await.unwrap()[0];
    assert_eq!(heartbeat.completed_at, completed);
    assert!(heartbeat.failed_at.unwrap() >= completed.unwrap());

    // Real bounded metrics; sustained backlog evidence resets after a
    // sampling gap or recovery.
    sqlx::query(
        "INSERT INTO business_workflow_runs(state) SELECT 'queued' FROM generate_series(1,8000)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let sample = |samples: &[policy::Sample], key: &str| {
        samples.iter().find(|s| s.key == key).unwrap().clone()
    };
    let samples = store.samples(clock() as f64).await.unwrap();
    assert_eq!(sample(&samples, "backlog").value, Some(0.8));
    assert!(sample(&samples, "backlog").high_since.is_some());
    assert!(sample(&samples, "database-slots").value.unwrap() >= 0.);
    sqlx::query("UPDATE operational_metric_health SET observed_at=clock_timestamp()-interval '121 seconds', high_since=clock_timestamp()-interval '1 hour' WHERE key='backlog'")
        .execute(&pool)
        .await
        .unwrap();
    let samples = store.samples(clock() as f64).await.unwrap();
    assert!(sample(&samples, "backlog").high_since.unwrap() > (clock() - 10_000) as f64);
    sqlx::query("DELETE FROM business_workflow_runs")
        .execute(&pool)
        .await
        .unwrap();
    let samples = store.samples(clock() as f64).await.unwrap();
    assert_eq!(sample(&samples, "backlog").value, Some(0.));
    assert_eq!(sample(&samples, "backlog").high_since, None);

    // AC-02: a stale job reaches a real HTTP inbox once under concurrent monitors.
    sqlx::query(&format!("UPDATE {namespace}.operational_job_health SET completed_at=clock_timestamp()-interval '61 minutes',failed_at=NULL WHERE key='agent.retention'"))
        .execute(&pool)
        .await
        .unwrap();
    let findings = policy::evaluate(&policy::Input {
        now: clock() as f64,
        jobs: &["agent.retention".to_owned()],
        heartbeats: &store.heartbeats().await.unwrap(),
        samples: &[],
        required_signals: &[],
    });
    assert_eq!(
        (findings[0].code.as_str(), findings[0].severity.as_str()),
        ("SWEEP_STALE", "page")
    );
    let inbox = inbox().await;
    let configuration = env(&[
        ("FORGE_ENVIRONMENT", "development"),
        ("FORGE_OPERATIONS_WEBHOOK_URL", &inbox.url),
        ("FORGE_OPERATIONS_WEBHOOK_TOKEN", &"t".repeat(43)),
    ]);
    let http = Http::new();
    let (first, other) = tokio::join!(
        monitor::dispatch(&findings, &store, &configuration, &http, false),
        monitor::dispatch(&findings, &second, &configuration, &http, false),
    );
    let (first, other) = (first.unwrap(), other.unwrap());
    assert_eq!(first.delivered + other.delivered, 1);
    assert_eq!(first.suppressed + other.suppressed, 1);
    let id = {
        let received = inbox.received.lock().unwrap();
        assert_eq!(received.len(), 1);
        assert_eq!(
            received[0].0["authorization"],
            format!("Bearer {}", "t".repeat(43))
        );
        assert_eq!(
            received[0].0["idempotency-key"],
            received[0].1["id"].as_str().unwrap()
        );
        assert_eq!(received[0].1["runbookUrl"], policy::RUNBOOK_URL);
        received[0].1["id"].as_str().unwrap().to_owned()
    };
    let receipts = store.receipts().await.unwrap();
    assert_eq!(
        receipts
            .iter()
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>(),
        [id.as_str()]
    );
    assert_eq!(
        monitor::dispatch(&findings, &store, &configuration, &http, false)
            .await
            .unwrap()
            .suppressed,
        1
    );

    // An expired owner is fenced; a new owner retries the same event.
    let alert = "f".repeat(64);
    let lease = store.claim(&alert).await.unwrap().unwrap();
    assert!(second.claim(&alert).await.unwrap().is_none());
    sqlx::query(&format!("UPDATE {namespace}.operational_alert_deliveries SET lease_until=clock_timestamp()-interval '1 second' WHERE id=$1"))
        .bind(&alert)
        .execute(&pool)
        .await
        .unwrap();
    let next = second.claim(&alert).await.unwrap().unwrap();
    let error = store.acknowledge(&alert, lease).await.unwrap_err();
    assert!(format!("{error:?}").contains("ownership changed"));
    second.acknowledge(&alert, next).await.unwrap();
    assert!(store.claim(&alert).await.unwrap().is_none());

    // AC-01: a genuinely closed connection yields only DATABASE_UNAVAILABLE.
    use sqlx::Connection;
    let connection = sqlx::PgConnection::connect(&url).await.unwrap();
    connection.close().await.unwrap();
    let code = readiness::code(
        readiness::Checks {
            configuration: readiness::check(|| async { Ok(true) }),
            database: readiness::check(|| async { Err(Fault) }),
            schema: readiness::check(|| async { Ok(true) }),
            ..Default::default()
        },
        readiness::DEFAULT_TIMEOUT,
    )
    .await;
    assert_eq!(
        (code.status(), code.body()),
        (
            503,
            json!({"status":"unhealthy","code":"DATABASE_UNAVAILABLE"})
        )
    );

    // FOR-33: dead and reconciliation-required outbox deliveries page once
    // through the same receipts, without subjects or payloads.
    sqlx::query(&format!("CREATE TABLE {namespace}.background_jobs(kind text,state text,scheduled_at timestamptz DEFAULT now(),updated_at timestamptz DEFAULT now(),input jsonb)"))
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO background_jobs(kind,state,input) VALUES('outbox-delivery-v1:fixture','dead','{\"workspaceId\":\"PRIVATE-workspace\"}'),('outbox-delivery-v1:fixture','completed',NULL),('other-kind','dead',NULL)")
        .execute(&pool)
        .await
        .unwrap();
    let (sample, outbox) = store.outbox_health(clock() as f64).await.unwrap();
    assert_eq!(sample.key, "outbox-age");
    assert!(sample.since.is_some() && sample.value.unwrap() >= 0.);
    assert_eq!(outbox.len(), 1);
    assert_eq!(
        (
            outbox[0].code.as_str(),
            outbox[0].signal.as_str(),
            outbox[0].severity.as_str()
        ),
        ("OUTBOX_DEAD", "outbox.dead", "page")
    );
    assert_eq!(outbox[0].value, Some(1.));
    inbox.status.store(500, Ordering::SeqCst);
    assert_eq!(
        monitor::dispatch(&outbox, &store, &configuration, &http, false)
            .await
            .unwrap()
            .failed,
        1
    );
    inbox.status.store(204, Ordering::SeqCst);
    assert_eq!(
        monitor::dispatch(&outbox, &store, &configuration, &http, false)
            .await
            .unwrap()
            .delivered,
        1
    );
    assert_eq!(
        monitor::dispatch(&outbox, &store, &configuration, &http, false)
            .await
            .unwrap()
            .suppressed,
        1
    );
    {
        let received = inbox.received.lock().unwrap();
        let page = &received.last().unwrap().1;
        assert_eq!(
            (page["code"].as_str(), page["signal"].as_str()),
            (Some("OUTBOX_DEAD"), Some("outbox.dead"))
        );
        let text = page.to_string();
        assert!(
            !text.contains("PRIVATE-")
                && !text.contains("workspaceId")
                && !text.contains("payload")
        );
    }
    // The enabled monitor replaces a stale stored outbox sample with the live
    // collector and pages reconciliation without a missing/stale signal.
    sqlx::query("UPDATE background_jobs SET state='reconcile' WHERE state='dead' AND kind LIKE 'outbox-delivery-v1:%'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO operational_metric_health(key,value,observed_at) VALUES('outbox-age',0,clock_timestamp()-interval '1 day') ON CONFLICT(key) DO UPDATE SET observed_at=EXCLUDED.observed_at")
        .execute(&pool)
        .await
        .unwrap();
    let mut enabled = configuration.clone();
    enabled.insert("FORGE_MONITOR_OUTBOX".into(), "true".into());
    enabled.insert("FORGE_MONITORED_JOBS".into(), "agent.retention".into());
    let before = inbox.received.lock().unwrap().len();
    let result = monitor::run(&store, &enabled, clock(), &http, false)
        .await
        .unwrap();
    assert!(result["delivered"].as_u64().unwrap() > 0);
    let pages: Vec<Value> = inbox.received.lock().unwrap()[before..]
        .iter()
        .map(|(_, b)| b.clone())
        .collect();
    assert!(pages.iter().any(
        |p| p["code"] == "OUTBOX_RECONCILIATION_REQUIRED" && p["signal"] == "outbox.reconcile"
    ));
    assert!(!pages.iter().any(|p| p["signal"] == "outbox-age"));
    pool.close().await;
    sqlx::query(&format!("DROP SCHEMA {namespace} CASCADE"))
        .execute(&admin)
        .await
        .unwrap();
}

// ---- the routed web monitor ------------------------------------------------

/// A ready development web configuration from the source-evaluated grid, on
/// the local artifact adapter.
fn ready_web() -> Env {
    let case = REFERENCE["config"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| {
            case["service"] == "app"
                && case["output"]["ready"] == true
                && case["output"]["environment"] == "development"
        })
        .unwrap();
    let mut env: Env = case["env"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
        .collect();
    env.remove("BLOB_READ_WRITE_TOKEN");
    env.remove("BLOB_STORE_ID");
    env.insert("FORGE_FEATURE_AGENT_UI".into(), "false".into());
    assert!(forge_core::operations::config::inspect(&env, "app", Default::default()).ready);
    env
}

async fn journal(pool: &PgPool) {
    let mut transaction = pool.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(64673502)")
        .execute(&mut *transaction)
        .await
        .unwrap();
    for statement in [
        "CREATE SCHEMA IF NOT EXISTS drizzle",
        "CREATE TABLE IF NOT EXISTS drizzle.__drizzle_migrations(id serial PRIMARY KEY,hash text NOT NULL,created_at bigint)",
    ] {
        sqlx::query(statement)
            .execute(&mut *transaction)
            .await
            .unwrap();
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM drizzle.__drizzle_migrations")
        .fetch_one(&mut *transaction)
        .await
        .unwrap();
    if count == 0 {
        for row in readiness::manifest() {
            sqlx::query("INSERT INTO drizzle.__drizzle_migrations(hash,created_at) VALUES($1,$2)")
                .bind(&row.hash)
                .bind(row.created_at)
                .execute(&mut *transaction)
                .await
                .unwrap();
        }
    }
    transaction.commit().await.unwrap();
}

#[tokio::test]
async fn routed_web_readiness_follows_the_reference_boundaries_in_order() {
    let pool = database("FORGE_RUST_OPERATIONS_TEST_DATABASE_URL").await;
    journal(&pool).await;
    let request = || {
        Request::get("/api/health/ready")
            .body(Body::empty())
            .unwrap()
    };
    let unused = Fake::new(|_| Err(Fault));
    let code = |body: &str| serde_json::from_str::<Value>(body).unwrap()["code"].clone();

    let (status, headers, body) = call(
        state(Some(&pool), settings(ready_web(), unused.clone())),
        request(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap(),
        json!({"status":"ok","code":"READY"})
    );
    assert_eq!(headers["cache-control"], "no-store");
    assert_eq!(headers["x-content-type-options"], "nosniff");

    let (status, _, body) = call(
        state(Some(&pool), settings(Env::new(), unused.clone())),
        request(),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(code(&body), "CONFIGURATION_INVALID");

    // A host composed without a database is never ready.
    let (status, _, body) = call(
        state(None, settings(ready_web(), unused.clone())),
        request(),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(code(&body), "DATABASE_UNAVAILABLE");

    // Nothing listens on port 9; the lazy pool fails on first use.
    let unreachable = PgPoolOptions::new()
        .acquire_timeout(std::time::Duration::from_secs(1))
        .connect_lazy("postgresql://forge@127.0.0.1:9/forge_rust_operations")
        .unwrap();
    let (status, _, body) = call(
        state(Some(&unreachable), settings(ready_web(), unused.clone())),
        request(),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(code(&body), "DATABASE_UNAVAILABLE");
    assert!(unused.sent().is_empty());

    // With the native transport, readiness probes the Rust runtime, not EVE.
    let case = REFERENCE["config"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| {
            case["service"] == "app"
                && case["output"]["ready"] == true
                && case["output"]["environment"] == "development"
                && case["env"]["FORGE_FEATURE_AGENT_UI"] == "true"
        })
        .unwrap();
    let mut native: Env = case["env"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
        .collect();
    native.remove("BLOB_READ_WRITE_TOKEN");
    native.remove("BLOB_STORE_ID");
    native.insert("FORGE_RUST_AGENT_TRANSPORT".into(), "native".into());
    native.insert(
        "FORGE_NATIVE_AGENT_RUNTIME_URL".into(),
        "http://127.0.0.1:3101".into(),
    );
    assert!(forge_core::operations::config::inspect(&native, "app", Default::default()).ready);
    for (runtime_status, expected) in [(200, "READY"), (503, "RUNTIME_UNAVAILABLE")] {
        let runtime = Fake::new(move |_| {
            Ok(Inbound {
                status: runtime_status,
                content_type: Some("application/json".into()),
                body: if runtime_status == 200 {
                    br#"{"status":"ok","code":"READY"}"#.to_vec()
                } else {
                    br#"{"status":"unhealthy","code":"SCHEMA_NOT_READY"}"#.to_vec()
                },
            })
        });
        let (_, _, body) = call(
            state(Some(&pool), settings(native.clone(), runtime.clone())),
            request(),
        )
        .await;
        assert_eq!(code(&body), expected, "{body}");
        let sent = runtime.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].url.as_str(), "http://127.0.0.1:3101/health/ready");
    }
}

#[tokio::test]
async fn web_monitor_route_delivers_once_and_falls_back_when_readiness_or_collection_fails() {
    let pool = database("FORGE_RUST_OPERATIONS_TEST_DATABASE_URL").await;
    journal(&pool).await;
    let inbox = inbox().await;
    let secret = "c".repeat(43);
    let mut configuration = ready_web();
    for (key, value) in [
        ("FORGE_OPERATIONS_MONITOR_ENABLED", "true"),
        ("CRON_SECRET", secret.as_str()),
        ("FORGE_OPERATIONS_WEBHOOK_URL", inbox.url.as_str()),
        ("FORGE_OPERATIONS_WEBHOOK_TOKEN", &"t".repeat(43)),
        ("FORGE_MONITORED_JOBS", "agent.retention"),
    ] {
        configuration.insert(key.into(), value.into());
    }
    let store = MonitorStore::new(pool.clone());
    store.heartbeat("agent.retention", true).await.unwrap();
    sqlx::query("UPDATE operational_job_health SET completed_at=clock_timestamp()-interval '61 minutes',failed_at=NULL WHERE key='agent.retention'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM operational_alert_deliveries")
        .execute(&pool)
        .await
        .unwrap();
    let request = || {
        Request::get("/api/internal/operations-monitor")
            .header("authorization", format!("Bearer {secret}"))
            .body(Body::empty())
            .unwrap()
    };
    let run = |configuration: Env| {
        let state = state(Some(&pool), settings(configuration, Arc::new(Http::new())));
        telemetry::capture(call(state, request()))
    };

    let ((status, headers, body), lines) = run(configuration.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(headers["cache-control"], "no-store");
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap(),
        json!({"status":"unhealthy","findings":1,"delivered":1,"suppressed":0,"failed":0})
    );
    let health: Vec<Value> = lines
        .iter()
        .map(|l| serde_json::from_str(l).unwrap())
        .filter(|r: &Value| r["event"] == "forge.job.health")
        .collect();
    assert_eq!(health.len(), 1);
    assert_eq!(health[0]["operation"], "operations.monitor");
    assert_eq!(health[0]["count"].as_f64(), Some(1.));
    assert_eq!(health[0]["failures"].as_f64(), Some(0.));
    let ((_, _, body), _) = run(configuration.clone()).await;
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap(),
        json!({"status":"unhealthy","findings":1,"delivered":0,"suppressed":1,"failed":0})
    );
    assert_eq!(inbox.received.lock().unwrap().len(), 1);
    assert_eq!(inbox.received.lock().unwrap()[0].1["code"], "SWEEP_STALE");

    // An unsuccessful inbox leaves the episode unacknowledged and retryable.
    sqlx::query("DELETE FROM operational_alert_deliveries")
        .execute(&pool)
        .await
        .unwrap();
    inbox.status.store(500, Ordering::SeqCst);
    let ((status, _, body), _) = run(configuration.clone()).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap(),
        json!({"status":"delivery-failed","findings":1,"delivered":0,"suppressed":0,"failed":1})
    );
    let pending: i64 = sqlx::query_scalar("SELECT count(*) FROM operational_alert_deliveries WHERE delivered_at IS NULL AND lease_until<=clock_timestamp()")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(pending, 1);
    inbox.status.store(204, Ordering::SeqCst);

    // A collector failure still pages with the hourly fallback identity. The
    // metrics table is genuinely unavailable (this database is owned here).
    sqlx::query("ALTER TABLE operational_metric_health RENAME TO operational_metric_health_paused")
        .execute(&pool)
        .await
        .unwrap();
    let ((status, _, body), _) = run(configuration.clone()).await;
    sqlx::query("ALTER TABLE operational_metric_health_paused RENAME TO operational_metric_health")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap(),
        json!({"status":"collector-failed","findings":1,"delivered":1,"suppressed":0,"failed":1})
    );
    let fallback = inbox.received.lock().unwrap().last().unwrap().1.clone();
    assert_eq!(
        (fallback["code"].as_str(), fallback["signal"].as_str()),
        (Some("SIGNAL_MISSING"), Some("operational-collector"))
    );
    assert_eq!(fallback["since"].as_f64().unwrap() % 3_600_000., 0.);

    // Readiness failure reaches the operator without touching receipts; an
    // unsupported monitored job is a configuration failure like any other.
    let mut unsupported = configuration.clone();
    unsupported.insert("FORGE_MONITORED_JOBS".into(), "unknown.job".into());
    let ((status, _, _), _) = run(unsupported).await;
    assert_eq!(status, StatusCode::OK);
    let fallback = inbox.received.lock().unwrap().last().unwrap().1.clone();
    assert_eq!(fallback["signal"], "CONFIGURATION_INVALID");
    let mut unready = configuration.clone();
    unready.remove("BETTER_AUTH_SECRET");
    let ((status, _, body), _) = run(unready.clone()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap(),
        json!({"status":"unhealthy","findings":1,"delivered":1,"suppressed":0,"failed":0})
    );
    let fallback = inbox.received.lock().unwrap().last().unwrap().1.clone();
    assert_eq!(
        (fallback["code"].as_str(), fallback["signal"].as_str()),
        (Some("READINESS_FAILED"), Some("CONFIGURATION_INVALID"))
    );
    // When even the fallback cannot be delivered, the failure stays redacted.
    inbox.status.store(500, Ordering::SeqCst);
    let ((status, _, body), _) = run(unready).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        body,
        r#"{"status":"monitor-failed","code":"MONITOR_FAILED"}"#
    );
}

// ---- operator diagnostics ---------------------------------------------------

fn check_env(extra: &[(&str, &str)]) -> Env {
    let mut env = env(&[
        ("FORGE_ENVIRONMENT_CHECK_TOKEN_SHA256", &digest(TOKEN)),
        (
            "FORGE_ENVIRONMENT_CHECK_EXPIRES_AT",
            &time::iso(clock() + 600_000),
        ),
        (
            "DATABASE_URL",
            "postgresql://reader:private-password@db-fixture.example.test/forge",
        ),
    ]);
    for (k, v) in extra {
        env.insert((*k).into(), (*v).into());
    }
    env
}

#[tokio::test]
async fn environment_check_returns_identity_only_after_authorization() {
    let pool = database("FORGE_RUST_OPERATIONS_TEST_DATABASE_URL").await;
    journal(&pool).await;
    let fake = Fake::new(|_| unreachable!("development identity needs no peer"));
    let (status, headers, text) = call(
        state(Some(&pool), settings(check_env(&[]), fake.clone())),
        probe(
            Method::GET,
            "/api/internal/environment",
            TOKEN,
            Body::empty(),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!(headers["cache-control"], "no-store");
    let body: Value = serde_json::from_str(&text).unwrap();
    let database: String = sqlx::query_scalar("SELECT current_database()::text")
        .fetch_one(&pool)
        .await
        .unwrap();
    let manifest = readiness::manifest();
    let row = &body["database"];
    assert_eq!(row["host"], "db-fixture.example.test");
    assert_eq!(row["challenge"], CHALLENGE);
    assert_eq!(row["database"], database);
    assert_eq!(row["branch"], "br-operations-fixture");
    assert_eq!(row["transaction_read_only"], "on");
    assert_eq!(row["resource_files_present"], true);
    assert_eq!(row["migration_count"], manifest.len());
    assert_eq!(row["migration_hash"], manifest.last().unwrap().hash);
    assert_eq!(body["stagingRuntime"], Value::Null);
    assert_eq!(
        body["artifacts"],
        json!({"adapter":"local-filesystem","directoryConfigured":false,"durableBucket":null})
    );
    assert!(!text.contains("private-password"));
    assert!(time::parse(body["checkedAt"].as_str().unwrap()).is_some());

    // Denied and malformed probes never reach the database.
    for (token, challenge, status) in [
        ("b".repeat(43), CHALLENGE.to_owned(), StatusCode::NOT_FOUND),
        (
            TOKEN.to_owned(),
            "not-a-challenge".to_owned(),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let request = Request::get("/api/internal/environment")
            .header("authorization", format!("Bearer {token}"))
            .header("x-environment-check-challenge", challenge)
            .body(Body::empty())
            .unwrap();
        let (code, headers, _) =
            call(state(None, settings(check_env(&[]), fake.clone())), request).await;
        assert_eq!(code, status);
        assert_eq!(headers["cache-control"], "no-store");
    }
    // Database errors are redacted.
    let (status, _, text) = call(
        state(None, settings(check_env(&[]), fake.clone())),
        probe(
            Method::GET,
            "/api/internal/environment",
            TOKEN,
            Body::empty(),
        ),
    )
    .await;
    assert_eq!(
        (status, text.as_str()),
        (StatusCode::SERVICE_UNAVAILABLE, FAILED)
    );

    // Staging includes the reviewed runtime's health through the peer identity.
    let staging_env = check_env(&[
        ("FORGE_ENVIRONMENT", "staging"),
        ("VERCEL_PROJECT_ID", &staging("webProjectId")),
        ("VERCEL_OIDC_TOKEN", "oidc-fixture"),
    ]);
    let peer = Fake::new(|_| {
        Ok(Inbound {
            status: 200,
            content_type: Some("application/json".into()),
            body: br#"{"ok":true,"status":"ready"}"#.to_vec(),
        })
    });
    let (status, _, text) = call(
        state(Some(&pool), settings(staging_env.clone(), peer.clone())),
        probe(
            Method::GET,
            "/api/internal/environment",
            TOKEN,
            Body::empty(),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let body: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        body["stagingRuntime"],
        json!({"origin": staging("runtimeOrigin"), "health": {"ok": true, "status": "ready"}})
    );
    let sent = peer.sent();
    assert_eq!(
        sent[0].url.as_str(),
        format!("{}/eve/v1/health", staging("runtimeOrigin"))
    );
    assert_eq!(
        header(&sent[0], "x-vercel-trusted-oidc-idp-token"),
        Some("oidc-fixture")
    );
    let unready = Fake::new(|_| {
        Ok(Inbound {
            status: 200,
            content_type: Some("application/json".into()),
            body: br#"{"ok":false}"#.to_vec(),
        })
    });
    let (status, _, text) = call(
        state(Some(&pool), settings(staging_env, unready)),
        probe(
            Method::GET,
            "/api/internal/environment",
            TOKEN,
            Body::empty(),
        ),
    )
    .await;
    assert_eq!(
        (status, text.as_str()),
        (StatusCode::SERVICE_UNAVAILABLE, FAILED)
    );
}

#[tokio::test]
async fn storage_check_roundtrips_one_synthetic_object_and_rejects_corruption() {
    let root = std::env::temp_dir().join(format!("forge-operations-storage-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let storage = forge_server::files::storage::Storage::local(&root).unwrap();
    let object = Uuid::new_v4().to_string();
    let configuration = check_env(&[("FORGE_STORAGE_CHECK_OBJECT_ID", &object)]);
    let quiet = Fake::new(|_| unreachable!("storage check needs no peer"));
    let run = |configuration: Env, body: &str, token: &str| {
        let mut settings = settings(configuration, quiet.clone());
        settings.storage = Some(storage.clone());
        call(
            state(None, settings),
            probe(
                Method::POST,
                "/api/internal/storage",
                token,
                Body::from(body.to_owned()),
            ),
        )
    };
    let content = format!("FOR-34 private production verification {object}");
    let checksum = digest(&content);
    for (action, deleted) in [("write", false), ("read", false), ("delete", true)] {
        let (status, headers, text) = run(
            configuration.clone(),
            &json!({"action": action}).to_string(),
            TOKEN,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{action}: {text}");
        assert_eq!(headers["cache-control"], "no-store");
        assert_eq!(
            serde_json::from_str::<Value>(&text).unwrap(),
            json!({
                "action": action,
                "checksum": checksum,
                "sizeBytes": content.len(),
                "verified": true,
                "deleted": deleted,
                "challenge": CHALLENGE,
                "deploymentId": null,
                "sourceRevision": null,
                "storeId": null,
            })
        );
    }
    // Missing bytes, corrupt bytes, unknown actions and invalid objects fail closed.
    use forge_core::agents::files::Blobs;
    let mut failures = vec![
        (configuration.clone(), json!({"action": "read"}).to_string()),
        (configuration.clone(), json!({"action": "list"}).to_string()),
        (configuration.clone(), "null".to_owned()),
        (configuration.clone(), "{".to_owned()),
        (
            check_env(&[("FORGE_STORAGE_CHECK_OBJECT_ID", "../etc/passwd")]),
            json!({"action": "write"}).to_string(),
        ),
        (check_env(&[]), json!({"action": "write"}).to_string()),
    ];
    for (configuration, body) in failures.drain(..) {
        let (status, _, text) = run(configuration, &body, TOKEN).await;
        assert_eq!(
            (status, text.as_str()),
            (StatusCode::SERVICE_UNAVAILABLE, FAILED),
            "{body}"
        );
    }
    storage
        .put(&format!("files/{object}"), b"corrupt".to_vec())
        .await
        .unwrap();
    let (status, _, _) = run(
        configuration.clone(),
        &json!({"action": "read"}).to_string(),
        TOKEN,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let (status, _, _) = run(
        configuration.clone(),
        &json!({"action": "delete"}).to_string(),
        &"b".repeat(43),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        storage
            .get(&format!("files/{object}"), 64)
            .await
            .unwrap()
            .is_some()
    );
    std::fs::remove_dir_all(root).unwrap();
}

// ---- recovery key export ------------------------------------------------------

#[tokio::test]
async fn recovery_key_export_seals_readable_coverage_for_the_fixed_recipient_only() {
    use rsa::{Oaep, RsaPrivateKey, pkcs8::EncodePublicKey};
    let pool = database("FORGE_RUST_OPERATIONS_TEST_DATABASE_URL").await;
    let private = RsaPrivateKey::new(&mut rand::rngs::OsRng, 3072).unwrap();
    let public = private
        .to_public_key()
        .to_public_key_pem(rsa::pkcs8::LineEnding::LF)
        .unwrap();
    let encode = |bytes: [u8; 32]| base64::engine::general_purpose::STANDARD.encode(bytes);
    let (model_key, journal_key) = (encode(rand::random()), encode(rand::random()));
    let vault = forge_identity::model_vault::Vault::new(&model_key).unwrap();
    let workspace = format!("workspace-{}", Uuid::new_v4());
    let (model_id, meeting_id) = (Uuid::new_v4(), Uuid::new_v4());
    let model_secret = vault
        .seal("fixture-model", &format!("{workspace}:{model_id}"))
        .unwrap();
    let meeting_secret = vault
        .seal(
            "fixture-meeting",
            &format!("meeting:{workspace}:{meeting_id}"),
        )
        .unwrap();
    // Owned disposable database: bypass unrelated ownership foreign keys.
    let mut connection = pool.acquire().await.unwrap();
    sqlx::query("SET session_replication_role = replica")
        .execute(&mut *connection)
        .await
        .unwrap();
    sqlx::query("INSERT INTO model_connections(id,workspace_id,scope,provider,kind,execution_kind,locality,billing_mode,credential_owner,display_name,secret_reference,created_by_user_id) VALUES($1,$2,'workspace','openai','api-key','forge-native','server-capable','pay-as-you-go','forge-server-vault','Fixture',$3,'user-fixture')")
        .bind(model_id).bind(&workspace).bind(&model_secret).execute(&mut *connection).await.unwrap();
    sqlx::query("INSERT INTO call_connections(id,workspace_id,user_id,team_id,provider,secret) VALUES($1,$2,'user-fixture',$3,'zoom',$4)")
        .bind(meeting_id).bind(&workspace).bind(Uuid::new_v4()).bind(&meeting_secret).execute(&mut *connection).await.unwrap();
    sqlx::query("SET session_replication_role = origin")
        .execute(&mut *connection)
        .await
        .unwrap();
    drop(connection);

    let now = clock();
    let configuration = env(&[
        ("FORGE_RECOVERY_KEY_EXPORT_TOKEN_SHA256", &digest(TOKEN)),
        (
            "FORGE_RECOVERY_KEY_EXPORT_EXPIRES_AT",
            &time::iso(now + 60_000),
        ),
        ("FORGE_MODEL_CREDENTIAL_KEK", &model_key),
        ("FORGE_RECOVERY_JOURNAL_SIGNING_KEY", &journal_key),
        ("FORGE_RECOVERY_PUBLIC_KEY", &public),
        (
            "DATABASE_URL",
            "postgresql://fixture:private-password@ep-fixture-pooler.eu-west-2.aws.neon.tech/forge?sslmode=require",
        ),
        ("BLOB_STORE_ID", "store_fixture"),
        ("FORGE_SOURCE_REVISION", REVISION),
    ]);
    let quiet = Fake::new(|_| unreachable!("key export never calls out"));
    let export = |configuration: Env, token: &str| {
        call(
            state(Some(&pool), settings(configuration, quiet.clone())),
            probe(
                Method::POST,
                "/api/internal/recovery-key-export",
                token,
                Body::empty(),
            ),
        )
    };
    let (status, headers, text) = export(configuration.clone(), TOKEN).await;
    assert_eq!(status, StatusCode::OK, "{}", text.len());
    assert_eq!(headers["cache-control"], "no-store");
    for secret in [
        &model_key,
        &journal_key,
        "fixture-model",
        "fixture-meeting",
        "private-password",
    ] {
        assert!(!text.contains(secret));
    }
    let capsule: Value = serde_json::from_str(&text).unwrap();
    let total = |table: &str| {
        let pool = pool.clone();
        let query = format!(
            "SELECT count(*) FROM {table} WHERE {} IS NOT NULL",
            if table == "model_connections" {
                "secret_reference"
            } else {
                "secret"
            }
        );
        async move {
            sqlx::query_scalar::<_, i64>(&query)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    assert_eq!(
        capsule["credentialCounts"],
        json!({"model": total("model_connections").await, "meeting": total("call_connections").await})
    );
    let database: String = sqlx::query_scalar("SELECT current_database()::text")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        capsule["source"],
        json!({"branchId": "br-operations-fixture", "host": "ep-fixture.eu-west-2.aws.neon.tech", "database": database, "storeId": "store_fixture"})
    );
    assert_eq!(capsule["version"], 1);
    assert_eq!(capsule["sourceRevision"], REVISION);
    assert_eq!(capsule["challenge"], CHALLENGE);
    let spki = private.to_public_key().to_public_key_der().unwrap();
    assert_eq!(
        capsule["publicKeyFingerprint"],
        hex::encode(Sha256::digest(spki.as_bytes()))
    );
    assert_eq!(
        capsule.as_object().unwrap().keys().collect::<Vec<_>>(),
        [
            "version",
            "source",
            "sourceRevision",
            "createdAt",
            "challenge",
            "publicKeyFingerprint",
            "credentialFingerprint",
            "credentialCounts",
            "encryptedKeys"
        ]
    );
    let sealed = base64::engine::general_purpose::STANDARD
        .decode(capsule["encryptedKeys"].as_str().unwrap())
        .unwrap();
    let opened = private
        .decrypt(
            Oaep::new_with_label::<Sha256, _>(operations::recovery::CAPSULE_LABEL),
            &sealed,
        )
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&opened).unwrap(),
        json!({"version": 1, "modelCredentialKek": model_key, "journalSigningKey": journal_key})
    );
    assert!(private.decrypt(Oaep::new::<Sha256>(), &sealed).is_err());

    // Undersized recipients are refused.
    let small = RsaPrivateKey::new(&mut rand::rngs::OsRng, 2048)
        .unwrap()
        .to_public_key()
        .to_public_key_pem(rsa::pkcs8::LineEnding::LF)
        .unwrap();
    let mut weak = configuration.clone();
    weak.insert("FORGE_RECOVERY_PUBLIC_KEY".into(), small);
    let (status, _, text) = export(weak, TOKEN).await;
    assert_eq!(
        (status, text.as_str()),
        (StatusCode::SERVICE_UNAVAILABLE, FAILED)
    );

    // An unreadable credential refuses attestation without leaking key material.
    let broken = Uuid::new_v4();
    let mut connection = pool.acquire().await.unwrap();
    sqlx::query("SET session_replication_role = replica")
        .execute(&mut *connection)
        .await
        .unwrap();
    sqlx::query("INSERT INTO model_connections(id,workspace_id,scope,provider,kind,execution_kind,locality,billing_mode,credential_owner,display_name,secret_reference,created_by_user_id) VALUES($1,$2,'workspace','openai','api-key','forge-native','server-capable','pay-as-you-go','forge-server-vault','Broken','not-a-vault-value','user-fixture')")
        .bind(broken).bind(&workspace).execute(&mut *connection).await.unwrap();
    let (status, headers, text) = export(configuration.clone(), TOKEN).await;
    assert_eq!(
        (status, text.as_str()),
        (StatusCode::SERVICE_UNAVAILABLE, FAILED)
    );
    assert_eq!(headers["cache-control"], "no-store");
    sqlx::query("DELETE FROM model_connections WHERE workspace_id=$1")
        .bind(&workspace)
        .execute(&mut *connection)
        .await
        .unwrap();
    sqlx::query("DELETE FROM call_connections WHERE workspace_id=$1")
        .bind(&workspace)
        .execute(&mut *connection)
        .await
        .unwrap();
    sqlx::query("SET session_replication_role = origin")
        .execute(&mut *connection)
        .await
        .unwrap();
    drop(connection);

    // Missing, wrong, expired, over-long and disabled authority: no collection.
    for fault in [
        "missing-token",
        "wrong-token",
        "expired",
        "too-long",
        "disabled",
    ] {
        let mut configuration = configuration.clone();
        match fault {
            "expired" => {
                configuration.insert(
                    "FORGE_RECOVERY_KEY_EXPORT_EXPIRES_AT".into(),
                    time::iso(now - 1),
                );
            }
            "too-long" => {
                configuration.insert(
                    "FORGE_RECOVERY_KEY_EXPORT_EXPIRES_AT".into(),
                    time::iso(now + 3_600_001 + 5_000),
                );
            }
            "disabled" => {
                configuration.insert(
                    "FORGE_RECOVERY_KEY_EXPORT_TOKEN_SHA256".into(),
                    String::new(),
                );
            }
            _ => {}
        }
        let request = match fault {
            "missing-token" => Request::post("/api/internal/recovery-key-export")
                .header("x-environment-check-challenge", CHALLENGE)
                .body(Body::empty())
                .unwrap(),
            "wrong-token" => probe(
                Method::POST,
                "/api/internal/recovery-key-export",
                &"z".repeat(43),
                Body::empty(),
            ),
            _ => probe(
                Method::POST,
                "/api/internal/recovery-key-export",
                TOKEN,
                Body::empty(),
            ),
        };
        // No database is configured: a collector would answer 503, not 404.
        let (status, _, text) =
            call(state(None, settings(configuration, quiet.clone())), request).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{fault}");
        assert!(!text.contains(&model_key));
    }
}

// ---- database release rehearsal -----------------------------------------------

fn staging_web(extra: &[(&str, &str)]) -> Env {
    let database = &POLICY["staging"]["database"];
    let url = format!(
        "postgresql://{}@{}/{}?sslmode=require",
        staging("databaseRole"),
        database["host"]
            .as_str()
            .unwrap()
            .replacen('.', "-pooler.", 1),
        database["database"].as_str().unwrap()
    );
    let mut env = env(&[
        ("FORGE_ENVIRONMENT", "staging"),
        ("VERCEL", "1"),
        ("VERCEL_PROJECT_ID", &staging("webProjectId")),
        ("FORGE_EXTERNAL_INTEGRATIONS", "disabled"),
        ("FORGE_AGENT_CHANNEL_SECRET", &"s".repeat(32)),
        ("BETTER_AUTH_URL", &staging("webOrigin")),
        ("EVE_AGENT_RUNTIME_URL", &staging("runtimeOrigin")),
        ("FORGE_AGENT_BLOB_ADAPTER", "vercel-private"),
        ("BLOB_STORE_ID", &staging("blobStoreId")),
        ("FORGE_BILLING_ENABLED", "false"),
        ("FORGE_BILLING_WEBHOOKS_ENABLED", "false"),
        ("DATABASE_URL", &url),
        ("VERCEL_OIDC_TOKEN", "oidc-fixture"),
        ("VERCEL_DEPLOYMENT_ID", "dpl_web"),
        ("FORGE_SOURCE_REVISION", REVISION),
    ]);
    for (k, v) in extra {
        env.insert((*k).into(), (*v).into());
    }
    assert!(forge_core::deployment::validate(&env, "web").is_ok());
    env
}

#[tokio::test]
async fn rehearsal_runs_version_specific_sql_only_inside_the_isolated_identity() {
    let pool = database("FORGE_RUST_OPERATIONS_TEST_DATABASE_URL").await;
    let run_id = Uuid::new_v4().to_string();
    let schema = forge_core::operations::rehearsal::schema(&run_id).unwrap();
    for statement in [
        format!("CREATE SCHEMA {schema}"),
        format!("CREATE TABLE {schema}.owner(run_id text PRIMARY KEY CHECK(run_id='{run_id}'))"),
        format!("INSERT INTO {schema}.owner VALUES('{run_id}')"),
        format!(
            "CREATE TABLE {schema}.releases(version text PRIMARY KEY, enabled boolean NOT NULL)"
        ),
        format!("INSERT INTO {schema}.releases VALUES('old',true),('bridge',true),('new',true)"),
        format!(
            "CREATE TABLE {schema}.records(id integer PRIMARY KEY, legacy_value text NOT NULL)"
        ),
        format!(
            "INSERT INTO {schema}.records SELECT n,'synthetic-'||n FROM generate_series(1,5) n"
        ),
    ] {
        sqlx::query(&statement).execute(&pool).await.unwrap();
    }
    let database: String = sqlx::query_scalar("SELECT current_database()::text")
        .fetch_one(&pool)
        .await
        .unwrap();
    let identity = (database.clone(), "br-operations-fixture".to_owned());
    let quiet = Fake::new(|_| unreachable!("rehearsal never calls out"));
    let configuration = |version: &str| {
        staging_web(&[
            ("FORGE_DB_REHEARSAL_VERSION", version),
            ("FORGE_DB_REHEARSAL_RUN_ID", &run_id),
            ("FORGE_DB_REHEARSAL_TOKEN_SHA256", &digest(TOKEN)),
            (
                "FORGE_DB_REHEARSAL_EXPIRES_AT",
                &time::iso(clock() + 600_000),
            ),
        ])
    };
    let rehearse =
        |configuration: Env, identity: Option<(String, String)>, method: Method, query: &str| {
            let mut settings = settings(configuration, quiet.clone());
            settings.rehearsal_identity = identity;
            call(
                state(Some(&pool), settings),
                probe(
                    method,
                    &format!("/api/internal/database-release-rehearsal{query}"),
                    TOKEN,
                    Body::empty(),
                ),
            )
        };
    let (status, headers, text) = rehearse(
        configuration("old"),
        Some(identity.clone()),
        Method::GET,
        "?id=1",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!(headers["cache-control"], "no-store");
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap(),
        json!({
            "challenge": CHALLENGE,
            "sourceRevision": REVISION,
            "deploymentId": "dpl_web",
            "runId": run_id,
            "result": {"version": "old", "id": 1, "value": "synthetic-1"},
        })
    );
    let (status, _, text) = rehearse(
        configuration("old"),
        Some(identity.clone()),
        Method::POST,
        "?id=6&value=written",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap()["result"],
        json!({"version":"old","id":6,"value":"written"})
    );
    // Invalid inputs, GET writes, the new column before expansion, a retired
    // release and a foreign database identity all fail closed.
    for (version, identity, method, query) in [
        ("old", Some(identity.clone()), Method::GET, "?id=1&value=x"),
        ("old", Some(identity.clone()), Method::GET, "?id=0"),
        ("old", Some(identity.clone()), Method::GET, "?id=1.5"),
        ("old", Some(identity.clone()), Method::GET, "?id=1001"),
        (
            "old",
            Some(identity.clone()),
            Method::POST,
            &format!("?id=1&value={}", "x".repeat(201)),
        ),
        ("new", Some(identity.clone()), Method::GET, "?id=1"),
        (
            "old",
            Some((database.clone(), "br-production".to_owned())),
            Method::GET,
            "?id=1",
        ),
        ("old", None, Method::GET, "?id=1"),
    ] {
        let (status, _, text) = rehearse(configuration(version), identity, method, query).await;
        assert_eq!(
            (status, text.as_str()),
            (StatusCode::SERVICE_UNAVAILABLE, FAILED),
            "{version} {query}"
        );
    }
    sqlx::query(&format!(
        "UPDATE {schema}.releases SET enabled=false WHERE version='old'"
    ))
    .execute(&pool)
    .await
    .unwrap();
    let (status, _, _) = rehearse(
        configuration("old"),
        Some(identity.clone()),
        Method::GET,
        "?id=1",
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let value: String = sqlx::query_scalar(&format!(
        "SELECT legacy_value FROM {schema}.records WHERE id=6"
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(value, "written");

    // Disabled, expired-too-long or foreign deployments get a bare 404.
    for (key, value) in [
        ("FORGE_ENVIRONMENT", "production"),
        ("VERCEL_PROJECT_ID", "prj_other"),
        ("FORGE_DB_REHEARSAL_RUN_ID", "public;DROP SCHEMA public"),
        ("FORGE_DB_REHEARSAL_VERSION", "future"),
        (
            "FORGE_DB_REHEARSAL_EXPIRES_AT",
            &time::iso(clock() + 7_300_000),
        ),
    ] {
        let mut env = configuration("bridge");
        env.insert(key.into(), value.into());
        let (status, headers, text) =
            rehearse(env, Some(identity.clone()), Method::GET, "?id=1").await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{key}");
        assert_eq!(text, "");
        assert!(headers.get("content-type").is_none());
    }
    let (status, _, _) = call(
        state(
            Some(&pool),
            settings(configuration("bridge"), quiet.clone()),
        ),
        probe(
            Method::PUT,
            "/api/internal/database-release-rehearsal?id=1",
            TOKEN,
            Body::empty(),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    sqlx::query(&format!("DROP SCHEMA {schema} CASCADE"))
        .execute(&pool)
        .await
        .unwrap();
}

// ---- staging acceptance across the web and runtime deployments -----------------

fn staging_runtime() -> Env {
    env(&[
        ("FORGE_ENVIRONMENT", "staging"),
        ("VERCEL", "1"),
        ("VERCEL_PROJECT_ID", &staging("runtimeProjectId")),
        ("FORGE_EXTERNAL_INTEGRATIONS", "disabled"),
        ("FORGE_AGENT_CHANNEL_SECRET", &"s".repeat(32)),
        ("FORGE_APP_ORIGIN", &staging("webOrigin")),
        ("VERCEL_OIDC_TOKEN", "oidc-fixture"),
        ("VERCEL_DEPLOYMENT_ID", "dpl_runtime"),
        ("FORGE_SOURCE_REVISION", REVISION),
        ("FORGE_OPERATIONS_CHECK_TOKEN_SHA256", &digest(TOKEN)),
        (
            "FORGE_OPERATIONS_CHECK_EXPIRES_AT",
            &time::iso(clock() + 600_000),
        ),
        ("FORGE_OBSERVABILITY_CHECK_TOKEN_SHA256", &digest(TOKEN)),
        (
            "FORGE_OBSERVABILITY_CHECK_EXPIRES_AT",
            &time::iso(clock() + 600_000),
        ),
    ])
}
fn runtime() -> Arc<Loopback> {
    Arc::new(Loopback {
        router: forge_agent_runtime::operations::router(
            forge_agent_runtime::operations::Settings {
                env: staging_runtime(),
                transport: Fake::new(|_| unreachable!("the runtime probes never call out")),
                clock,
                journal: None,
            },
        ),
        origin: staging("runtimeOrigin"),
        sent: Mutex::default(),
    })
}

#[tokio::test]
async fn operations_acceptance_proves_faults_and_once_only_delivery_to_the_runtime_inbox() {
    let pool = database("FORGE_RUST_OPERATIONS_TEST_DATABASE_URL").await;
    let namespace = format!("for30_{}", Uuid::new_v4().simple());
    for statement in [
        format!("CREATE SCHEMA {namespace}"),
        format!(
            "CREATE TABLE {namespace}.operational_job_health(key text PRIMARY KEY,completed_at timestamptz,failed_at timestamptz)"
        ),
        format!(
            "CREATE TABLE {namespace}.operational_alert_deliveries(id text PRIMARY KEY,lease_token uuid NOT NULL,lease_until timestamptz NOT NULL,delivered_at timestamptz,created_at timestamptz DEFAULT now() NOT NULL)"
        ),
        format!(
            "CREATE TABLE {namespace}.__drizzle_migrations(id serial,hash text,created_at bigint)"
        ),
        format!(
            "INSERT INTO {namespace}.operational_job_health VALUES('agent.retention',clock_timestamp()-interval '61 minutes',NULL)"
        ),
    ] {
        sqlx::query(&statement).execute(&pool).await.unwrap();
    }
    let configuration = staging_web(&[
        ("FORGE_OPERATIONS_CHECK_SCHEMA", &namespace),
        ("FORGE_OPERATIONS_CHECK_TOKEN_SHA256", &digest(TOKEN)),
        (
            "FORGE_OPERATIONS_CHECK_EXPIRES_AT",
            &time::iso(clock() + 600_000),
        ),
    ]);
    let peer = runtime();
    let (status, headers, text) = call(
        state(Some(&pool), settings(configuration.clone(), peer.clone())),
        probe(
            Method::POST,
            "/api/internal/operations-check",
            TOKEN,
            Body::empty(),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!(headers["cache-control"], "no-store");
    let body: Value = serde_json::from_str(&text).unwrap();
    let receipts: Vec<(String,)> = sqlx::query_as(&format!(
        "SELECT id FROM {namespace}.operational_alert_deliveries WHERE delivered_at IS NOT NULL"
    ))
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(receipts.len(), 1);
    assert_eq!(body["challenge"], CHALLENGE);
    assert_eq!(body["sourceRevision"], REVISION);
    assert_eq!(body["deploymentId"], "dpl_web");
    assert_eq!(
        body["schemaMissing"],
        json!({"httpStatus": 503, "status": "unhealthy", "code": "SCHEMA_NOT_READY"})
    );
    assert_eq!(
        body["databaseUnavailable"],
        json!({"httpStatus": 503, "status": "unhealthy", "code": "DATABASE_UNAVAILABLE"})
    );
    assert_eq!(
        body["delivery"],
        json!({"delivered": 1, "suppressed": 0, "failed": 0})
    );
    assert_eq!(
        body["retry"],
        json!({"delivered": 0, "suppressed": 1, "failed": 0})
    );
    assert_eq!(body["receipts"][0]["id"], receipts[0].0);
    assert!(time::parse(body["receipts"][0]["deliveredAt"].as_str().unwrap()).is_some());
    let sent = peer.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].url.as_str(),
        format!("{}/internal/operations-inbox", staging("runtimeOrigin"))
    );
    assert_eq!(
        header(&sent[0], "authorization"),
        Some(format!("Bearer {TOKEN}").as_str())
    );
    assert_eq!(
        header(&sent[0], "x-environment-check-challenge"),
        Some(CHALLENGE)
    );
    assert_eq!(
        header(&sent[0], "x-vercel-trusted-oidc-idp-token"),
        Some("oidc-fixture")
    );

    // Non-staging, wrong project, over-long expiry and anonymous probes are
    // denied before collection.
    for (key, value) in [
        ("FORGE_ENVIRONMENT", "production"),
        ("VERCEL_PROJECT_ID", &staging("runtimeProjectId")),
        (
            "FORGE_OPERATIONS_CHECK_EXPIRES_AT",
            &time::iso(clock() + 7_300_000),
        ),
        ("FORGE_OPERATIONS_CHECK_EXPIRES_AT", "invalid"),
    ] {
        let mut env = configuration.clone();
        env.insert(key.into(), value.into());
        let (status, _, text) = call(
            state(None, settings(env, peer.clone())),
            probe(
                Method::POST,
                "/api/internal/operations-check",
                TOKEN,
                Body::empty(),
            ),
        )
        .await;
        assert_eq!(
            (status, text.as_str()),
            (StatusCode::NOT_FOUND, ""),
            "{key}"
        );
    }
    let (status, _, _) = call(
        state(None, settings(configuration.clone(), peer.clone())),
        probe(
            Method::POST,
            "/api/internal/operations-check",
            &"z".repeat(43),
            Body::empty(),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let mut invalid = configuration;
    invalid.insert("FORGE_OPERATIONS_CHECK_SCHEMA".into(), "public".into());
    let (status, _, text) = call(
        state(Some(&pool), settings(invalid, peer.clone())),
        probe(
            Method::POST,
            "/api/internal/operations-check",
            TOKEN,
            Body::empty(),
        ),
    )
    .await;
    assert_eq!(
        (status, text.as_str()),
        (StatusCode::SERVICE_UNAVAILABLE, FAILED)
    );
    assert_eq!(peer.sent.lock().unwrap().len(), 1);
    sqlx::query(&format!("DROP SCHEMA {namespace} CASCADE"))
        .execute(&pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn observability_acceptance_correlates_one_injected_failure_across_deployments() {
    let configuration = staging_web(&[
        ("FORGE_OBSERVABILITY_CHECK_TOKEN_SHA256", &digest(TOKEN)),
        (
            "FORGE_OBSERVABILITY_CHECK_EXPIRES_AT",
            &time::iso(clock() + 600_000),
        ),
    ]);
    let peer = runtime();
    let correlation = "99999999-9999-4999-8999-999999999999";
    let request = Request::post("/api/internal/observability-check")
        .header("authorization", format!("Bearer {TOKEN}"))
        .header("x-environment-check-challenge", CHALLENGE)
        .header("x-correlation-id", correlation)
        .body(Body::empty())
        .unwrap();
    let ((status, headers, text), lines) = telemetry::capture(call(
        state(None, settings(configuration.clone(), peer.clone())),
        request,
    ))
    .await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!(headers["x-correlation-id"], correlation);
    let request_id = headers["x-request-id"].to_str().unwrap().to_owned();
    let body: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(body["challenge"], CHALLENGE);
    assert_eq!(body["deploymentId"], "dpl_web");
    assert_eq!(body["sourceRevision"], REVISION);
    assert_eq!(
        body["runtime"],
        json!({"deploymentId": "dpl_runtime", "sourceRevision": REVISION})
    );
    assert_eq!(body["scenario"], "synthetic-issue-write-failure");
    assert_eq!(body["outcome"], "passed");
    assert_eq!(body["errorCode"], "ISSUE_WRITE_FAILED");
    let envelope = &body["worker"]["envelope"];
    assert_eq!(body["worker"]["outcome"], "failed");
    assert_eq!(body["worker"]["errorCode"], "WORKER_EXECUTION_FAILED");
    assert_eq!(envelope["correlationId"], correlation);
    assert_eq!(envelope["requestId"], request_id);
    let records: Vec<Value> = lines
        .iter()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let events: Vec<&str> = records
        .iter()
        .map(|r| r["event"].as_str().unwrap())
        .collect();
    assert_eq!(
        events,
        [
            "forge.operation.started",
            "forge.run.linked",
            "forge.operation.failed",
            "forge.request.completed"
        ]
    );
    assert_eq!(records[2]["errorCode"], "ISSUE_WRITE_FAILED");
    assert_eq!(records[1]["runId"], envelope["runId"]);
    for line in &lines {
        for fixture in forge_core::operations::acceptance::FIXTURES {
            assert!(!line.contains(fixture));
        }
    }
    let sent = peer.sent.lock().unwrap().clone();
    assert_eq!(
        sent[0].url.as_str(),
        format!("{}/internal/observability-check", staging("runtimeOrigin"))
    );
    assert_eq!(header(&sent[0], "x-correlation-id"), Some(correlation));
    assert_eq!(
        header(&sent[0], "x-vercel-trusted-oidc-idp-token"),
        Some("oidc-fixture")
    );

    // A runtime that does not confirm the correlation is an acceptance failure.
    let liar = Fake::new(|request| {
        let mut envelope: Value = serde_json::from_slice(request.body.as_ref().unwrap()).unwrap();
        envelope["runId"] = json!("88888888-8888-4888-8888-888888888888");
        Ok(Inbound {
            status: 200,
            content_type: Some("application/json".into()),
            body: json!({"challenge": CHALLENGE, "deploymentId": "dpl_runtime", "sourceRevision": REVISION, "outcome": "failed", "errorCode": "WORKER_EXECUTION_FAILED", "envelope": envelope}).to_string().into_bytes(),
        })
    });
    let (status, headers, text) = call(
        state(None, settings(configuration.clone(), liar)),
        probe(
            Method::POST,
            "/api/internal/observability-check",
            TOKEN,
            Body::empty(),
        ),
    )
    .await;
    assert_eq!(
        (status, text.as_str()),
        (StatusCode::SERVICE_UNAVAILABLE, FAILED)
    );
    assert!(headers.contains_key("x-request-id"));
    let mut expired = configuration;
    expired.insert(
        "FORGE_OBSERVABILITY_CHECK_EXPIRES_AT".into(),
        time::iso(clock() + 7_300_000),
    );
    let (status, headers, text) = call(
        state(None, settings(expired, peer.clone())),
        probe(
            Method::POST,
            "/api/internal/observability-check",
            TOKEN,
            Body::empty(),
        ),
    )
    .await;
    assert_eq!((status, text.as_str()), (StatusCode::NOT_FOUND, ""));
    assert!(!headers.contains_key("x-request-id"));
}

// ---- inventory --------------------------------------------------------------------

/// Every internal operations route in the reference inventory is registered
/// with exactly its reference methods. Desktop release routes belong to 4e.
#[tokio::test]
async fn every_inventoried_internal_route_is_accounted_for() {
    let inventory: Value =
        serde_json::from_str(include_str!("../../../reference-inventory.json")).unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let earlier = [
        "cycle-rollover",
        "inbox-delivery",
        "issue-retention",
        "loops",
        "sla-jobs",
    ];
    let mut covered = Vec::new();
    for route in inventory["routes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r.as_str().unwrap())
    {
        let Some(name) = route
            .strip_prefix("apps/forge/src/routes/api/internal/")
            .and_then(|r| r.strip_suffix(".ts"))
        else {
            continue;
        };
        if name.starts_with("desktop/") || earlier.contains(&name) {
            continue;
        }
        let source = std::fs::read_to_string(root.join(route)).unwrap();
        let methods: Vec<Method> = [
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::PATCH,
        ]
        .into_iter()
        .filter(|m| source.contains(&format!("{}:", m.as_str())))
        .collect();
        assert!(!methods.is_empty(), "{name}");
        for method in [
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::PATCH,
        ] {
            let (status, _, _) = call(
                state(None, settings(Env::new(), Fake::new(|_| Err(Fault)))),
                Request::builder()
                    .method(method.clone())
                    .uri(format!("/api/internal/{name}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            if methods.contains(&method) {
                assert_eq!(status, StatusCode::NOT_FOUND, "{name} {method}");
            } else {
                assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{name} {method}");
            }
        }
        covered.push(name.to_owned());
    }
    covered.sort();
    assert_eq!(
        covered,
        [
            "database-release-rehearsal",
            "environment",
            "observability-check",
            "operations-check",
            "operations-monitor",
            "recovery-key-export",
            "storage",
        ]
    );
}
