//! Operator diagnostics: `/api/internal/{operations-check,observability-check,
//! storage,environment}`. Each authorizes before it touches a database,
//! storage client or peer; failures reply with a fixed body.
use super::{Settings, denied, header_value, monitor as alerts, probe, reply};
use crate::state::AppState;
use axum::{
    extract::{Request, State},
    http::HeaderValue,
    response::Response,
};
use forge_core::operations::Fault;
use forge_core::{
    agents::files::Blobs,
    deployment,
    operations::{
        Env, acceptance,
        check::Authority,
        config, monitor,
        peer::{self, Inbound, Outbound, Staging, Transport},
        readiness::{self, Checks},
        telemetry::{self, Correlation, Data, Failure},
        time,
    },
};
use forge_store::operations::MonitorStore;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::Connection;
use url::Url;
use uuid::Uuid;

fn database(state: &AppState) -> Result<sqlx::PgPool, Fault> {
    state.pool.as_ref().map(|db| db.pool().clone()).ok_or(Fault)
}

fn insert_some(object: &mut Map<String, Value>, key: &str, value: Option<&str>) {
    if let Some(value) = value {
        object.insert(key.into(), json!(value));
    }
}

/// Adds the probe challenge to each staged alert delivery.
struct Challenged<'a> {
    inner: &'a dyn Transport,
    challenge: &'a str,
}

#[async_trait::async_trait]
impl Transport for Challenged<'_> {
    async fn send(&self, request: Outbound) -> Result<Inbound, Fault> {
        self.inner
            .send(request.header("x-environment-check-challenge", self.challenge))
            .await
    }
}

fn health(code: readiness::Code) -> Value {
    let mut value = json!({"httpStatus": code.status()});
    if let (Some(object), Value::Object(body)) = (value.as_object_mut(), code.body()) {
        object.extend(body);
    }
    value
}

/// `runOperationsAcceptance`: readiness faults and an once-only alert to the
/// runtime's synthetic inbox, all inside the isolated `for30_` schema.
async fn operations_acceptance(
    settings: &Settings,
    pool: sqlx::PgPool,
    authorization: &str,
    challenge: String,
) -> Result<Value, Fault> {
    let env = &settings.env;
    deployment::validate(env, "web").map_err(|_| Fault)?;
    let schema = acceptance::health_check_schema(env).map_err(|_| Fault)?;
    let store = MonitorStore::isolated(pool.clone(), schema).map_err(|_| Fault)?;
    let checks = |database: bool| Checks {
        configuration: readiness::check(|| async { Ok(true) }),
        database: if database {
            readiness::check(|| async {
                sqlx::query("SELECT 1")
                    .execute(store.pool())
                    .await
                    .map(|_| true)
                    .map_err(|_| Fault)
            })
        } else {
            // A genuinely closed connection: the query cannot run.
            readiness::check(|| async { Err(Fault) })
        },
        schema: readiness::check(|| async { Ok(store.schema_ready().await) }),
        ..Default::default()
    };
    let missing = readiness::code(checks(true), readiness::DEFAULT_TIMEOUT).await;
    // The same database as the pool, as the reference reconnects to DATABASE_URL.
    let options = pool.connect_options();
    let connection = tokio::time::timeout(
        std::time::Duration::from_secs(4),
        sqlx::PgConnection::connect_with(&options),
    )
    .await
    .map_err(|_| Fault)?
    .map_err(|_| Fault)?;
    connection.close().await.map_err(|_| Fault)?;
    let unavailable = readiness::code(checks(false), readiness::DEFAULT_TIMEOUT).await;
    let findings = monitor::evaluate(&monitor::Input {
        now: settings.now() as f64,
        jobs: &["agent.retention".to_owned()],
        heartbeats: &store.heartbeats().await.map_err(|_| Fault)?,
        samples: &[],
        required_signals: &[],
    });
    if findings.len() != 1 || findings[0].code != "SWEEP_STALE" || findings[0].severity != "page" {
        return Err(Fault);
    }
    // The production dispatcher sends the alert over real HTTP to the protected
    // runtime's synthetic inbox. The token lives only in memory.
    let mut env: Env = env.clone();
    env.insert(
        "FORGE_OPERATIONS_WEBHOOK_URL".into(),
        Url::parse(Staging::runtime_origin())
            .and_then(|o| o.join("/internal/operations-inbox"))
            .map_err(|_| Fault)?
            .to_string(),
    );
    env.insert(
        "FORGE_OPERATIONS_WEBHOOK_TOKEN".into(),
        authorization.get(7..).unwrap_or("").to_owned(),
    );
    let transport = Challenged {
        inner: &*settings.transport,
        challenge: &challenge,
    };
    let delivery = alerts::dispatch(&findings, &store, &env, &transport, true).await?;
    let retry = alerts::dispatch(&findings, &store, &env, &transport, true).await?;
    let receipts = store.receipts().await.map_err(|_| Fault)?;
    let mut result = Map::new();
    result.insert("challenge".into(), json!(challenge));
    insert_some(
        &mut result,
        "sourceRevision",
        settings.var("FORGE_SOURCE_REVISION"),
    );
    insert_some(
        &mut result,
        "deploymentId",
        settings.var("VERCEL_DEPLOYMENT_ID"),
    );
    result.insert("schemaMissing".into(), health(missing));
    result.insert("databaseUnavailable".into(), health(unavailable));
    result.insert("delivery".into(), json!(delivery));
    result.insert("retry".into(), json!(retry));
    result.insert(
        "receipts".into(),
        receipts
            .into_iter()
            .map(|(id, at)| json!({"id": id, "deliveredAt": time::iso(at.timestamp_millis())}))
            .collect(),
    );
    Ok(Value::Object(result))
}

pub async fn operations_check(State(state): State<AppState>, request: Request) -> Response {
    let Some(settings) = super::settings(&state) else {
        return denied();
    };
    let now = settings.now();
    if !acceptance::staging_gate(
        request.method().as_str(),
        &settings.env,
        "web",
        "FORGE_OPERATIONS_CHECK_EXPIRES_AT",
        now,
    ) {
        return denied();
    }
    let authorization = header_value(request.headers(), "authorization").unwrap_or_default();
    let authority = Authority::from_env(
        &settings.env,
        "FORGE_OPERATIONS_CHECK_TOKEN_SHA256",
        "FORGE_OPERATIONS_CHECK_EXPIRES_AT",
    );
    reply(
        probe(request.headers(), authority, now, |challenge| async {
            let pool = database(&state)?;
            operations_acceptance(&settings, pool, &authorization, challenge).await
        })
        .await,
    )
}

/// A bounded failure carried through `observeCommand`.
struct Failed(Option<&'static str>);
impl Failure for Failed {
    fn code(&self) -> Option<&str> {
        self.0
    }
}

/// `runIssueWriteAcceptance`: an injected downstream failure inside one
/// command whose correlation the runtime worker must echo.
pub(crate) async fn issue_write_acceptance<F, Fut>(dispatch: F) -> Result<Value, Fault>
where
    F: FnOnce(Value) -> Fut,
    Fut: Future<Output = Result<Value, Fault>>,
{
    let run_id = Uuid::new_v4().to_string();
    let mut worker = None;
    let outcome: Result<(), Failed> = telemetry::observe_command("issues.write", async {
        let mut fields = telemetry::current().to_value();
        fields["runId"] = json!(run_id);
        let envelope = acceptance::envelope(&fields).map_err(|_| Failed(None))?;
        let mut correlation = Correlation::default();
        for (key, value) in envelope.as_object().into_iter().flatten() {
            correlation.set(key, value.as_str().unwrap_or_default());
        }
        telemetry::emit(
            "run.linked",
            "issues.write",
            Data {
                correlation,
                ..Default::default()
            },
        );
        let reported = dispatch(envelope.clone()).await.map_err(|_| Failed(None))?;
        worker = Some(reported.clone());
        if !acceptance::confirmed(&reported, &envelope) {
            return Err(Failed(None));
        }
        Err(Failed(Some("ISSUE_WRITE_FAILED")))
    })
    .await;
    match (outcome, worker) {
        (Err(Failed(Some("ISSUE_WRITE_FAILED"))), Some(worker)) => Ok(json!({
            "scenario": "synthetic-issue-write-failure",
            "outcome": "passed",
            "errorCode": "ISSUE_WRITE_FAILED",
            "worker": worker,
        })),
        // An unavailable or malformed worker is an acceptance failure.
        _ => Err(Fault),
    }
}

/// The web half: dispatches the envelope to the runtime peer and verifies the
/// worker's identity is the reviewed staging deployment.
async fn web_observability(
    settings: &Settings,
    authorization: &str,
    challenge: String,
) -> Result<Value, Fault> {
    let env = &settings.env;
    deployment::validate(env, "web").map_err(|_| Fault)?;
    let mut runtime = None;
    let (runtime_slot, challenge_ref) = (&mut runtime, &challenge);
    let result = issue_write_acceptance(|envelope| async move {
        let challenge = challenge_ref;
        let url = Url::parse(Staging::runtime_origin())
            .and_then(|o| o.join("/internal/observability-check"))
            .map_err(|_| Fault)?;
        let request = Outbound::new("POST", url, 20_000)
            .header("authorization", authorization)
            .header(
                "x-correlation-id",
                envelope["correlationId"].as_str().unwrap_or_default(),
            )
            .header("x-environment-check-challenge", challenge.as_str())
            .json(&envelope);
        let response = peer::send_with_identity(env, &*settings.transport, request).await?;
        if !response.ok() {
            return Err(Fault);
        }
        let body = response.text();
        if body.encode_utf16().count() > 2048 {
            return Err(Fault);
        }
        let value: Value = serde_json::from_str(&body).map_err(|_| Fault)?;
        let revision_matches = match (
            value.get("sourceRevision"),
            settings.var("FORGE_SOURCE_REVISION"),
        ) {
            (None, None) => true,
            (Some(Value::String(reported)), Some(expected)) => reported == expected,
            _ => false,
        };
        if value["challenge"] != json!(challenge.as_str())
            || !revision_matches
            || acceptance::deployment_id(value["deploymentId"].as_str()).is_none()
        {
            return Err(Fault);
        }
        *runtime_slot = Some(acceptance::identity(
            value["deploymentId"].as_str(),
            value["sourceRevision"].as_str(),
        ));
        Ok(json!({
            "outcome": value.get("outcome").cloned().unwrap_or(Value::Null),
            "errorCode": value.get("errorCode").cloned().unwrap_or(Value::Null),
            "envelope": acceptance::envelope(&value["envelope"])?,
        }))
    })
    .await?;
    let mut reply = Map::new();
    reply.insert("challenge".into(), json!(challenge));
    if let Value::Object(identity) = acceptance::env_identity(env) {
        reply.extend(identity);
    }
    if let Some(runtime) = runtime {
        reply.insert("runtime".into(), runtime);
    }
    if let Value::Object(result) = result {
        reply.extend(result);
    }
    Ok(Value::Object(reply))
}

/// Adds `x-request-id`/`x-correlation-id` to an observed response.
pub(crate) fn identify(
    mut response: Response,
    identity: Option<telemetry::RequestIdentity>,
) -> Response {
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

pub async fn observability_check(State(state): State<AppState>, request: Request) -> Response {
    let Some(settings) = super::settings(&state) else {
        return denied();
    };
    let now = settings.now();
    if !acceptance::staging_gate(
        request.method().as_str(),
        &settings.env,
        "web",
        "FORGE_OBSERVABILITY_CHECK_EXPIRES_AT",
        now,
    ) {
        return denied();
    }
    let headers = request.headers().clone();
    let supplied = header_value(&headers, "x-correlation-id")
        .or_else(|| header_value(&headers, "x-request-id"));
    let authorization = header_value(&headers, "authorization").unwrap_or_default();
    let (response, identity) = telemetry::observe_request(
        supplied.as_deref(),
        "http",
        |reply: &forge_core::operations::check::Reply| reply.status,
        async {
            let authority = Authority::from_env(
                &settings.env,
                "FORGE_OBSERVABILITY_CHECK_TOKEN_SHA256",
                "FORGE_OBSERVABILITY_CHECK_EXPIRES_AT",
            );
            probe(&headers, authority, now, |challenge| {
                web_observability(&settings, &authorization, challenge)
            })
            .await
        },
    )
    .await;
    identify(reply(response), identity)
}

/// `checkPrivateStorage`: only the operator-configured synthetic object.
pub(crate) async fn check_private_storage(
    action: &Value,
    object_id: Option<&str>,
    blobs: &dyn Blobs,
) -> Result<Value, Fault> {
    let id = object_id
        .filter(|id| forge_core::text::is_uuid(id))
        .ok_or(Fault)?;
    let action = action
        .as_str()
        .filter(|a| ["write", "read", "delete"].contains(a))
        .ok_or(Fault)?;
    let reference = format!("files/{id}");
    let content = format!("FOR-34 private production verification {id}").into_bytes();
    let checksum = hex::encode(Sha256::digest(&content));
    if action == "write" {
        blobs
            .put(&reference, content.clone())
            .await
            .map_err(|_| Fault)?;
    }
    if action == "delete" {
        blobs.delete(&reference).await.map_err(|_| Fault)?;
    }
    let actual = blobs.get(&reference, 1024).await.map_err(|_| Fault)?;
    let matches = actual.as_ref().is_some_and(|bytes| {
        bytes.len() == content.len() && hex::encode(Sha256::digest(bytes)) == checksum
    });
    if if action == "delete" {
        actual.is_some()
    } else {
        !matches
    } {
        return Err(Fault);
    }
    Ok(json!({
        "action": action,
        "checksum": checksum,
        "sizeBytes": content.len(),
        "verified": true,
        "deleted": action == "delete",
    }))
}

pub async fn storage(State(state): State<AppState>, request: Request) -> Response {
    let Some(settings) = super::settings(&state) else {
        return denied();
    };
    let settings: &Settings = &settings;
    let headers = request.headers().clone();
    let authority = Authority::from_env(
        &settings.env,
        "FORGE_ENVIRONMENT_CHECK_TOKEN_SHA256",
        "FORGE_ENVIRONMENT_CHECK_EXPIRES_AT",
    );
    reply(
        probe(
            &headers,
            authority,
            settings.now(),
            |challenge| async move {
                // No storage client exists before operator authorization.
                let body = super::body_text(request, 64 * 1024).await?;
                let body: Value = serde_json::from_str(&body).map_err(|_| Fault)?;
                if body.is_null() {
                    return Err(Fault);
                }
                let action = body.get("action").cloned().unwrap_or(Value::Null);
                let blobs = match &settings.storage {
                    Some(storage) => storage.clone(),
                    None => crate::files::storage::Storage::from_config(&settings.env)
                        .map_err(|_| Fault)?,
                };
                let Value::Object(mut result) = check_private_storage(
                    &action,
                    settings.var("FORGE_STORAGE_CHECK_OBJECT_ID"),
                    &blobs,
                )
                .await?
                else {
                    return Err(Fault);
                };
                result.insert("challenge".into(), json!(challenge));
                for (key, name) in [
                    ("deploymentId", "VERCEL_DEPLOYMENT_ID"),
                    ("sourceRevision", "FORGE_SOURCE_REVISION"),
                    ("storeId", "BLOB_STORE_ID"),
                ] {
                    result.insert(key.into(), json!(settings.var(name)));
                }
                Ok(Value::Object(result))
            },
        )
        .await,
    )
}

/// `readEnvironmentIdentity`: a read-only database identity, the staging peer's
/// health, and the selected artifact adapter without its credentials.
pub(crate) async fn environment_identity(
    settings: &Settings,
    pool: Option<sqlx::PgPool>,
    challenge: String,
) -> Result<Value, Fault> {
    let env = &settings.env;
    let pool = pool.ok_or(Fault)?;
    let mut transaction = pool.begin().await.map_err(|_| Fault)?;
    sqlx::query("SET TRANSACTION READ ONLY")
        .execute(&mut *transaction)
        .await
        .map_err(|_| Fault)?;
    sqlx::query("SET LOCAL statement_timeout = '5000ms'")
        .execute(&mut *transaction)
        .await
        .map_err(|_| Fault)?;
    #[derive(sqlx::FromRow)]
    struct Row {
        challenge: String,
        database: String,
        branch: Option<String>,
        postgres_version: String,
        transaction_read_only: String,
        artifact_count: i32,
        attachment_count: i32,
        resource_files_present: bool,
        migration_count: i32,
        migration_hash: Option<String>,
    }
    let row: Row = sqlx::query_as(
        "SELECT $1::text AS challenge,
                current_database()::text AS database,
                current_setting('neon.branch_id', true) AS branch,
                current_setting('server_version') AS postgres_version,
                current_setting('transaction_read_only') AS transaction_read_only,
                (SELECT count(*)::integer FROM agent_artifacts) AS artifact_count,
                (SELECT count(*)::integer FROM agent_attachments) AS attachment_count,
                to_regclass('public.resource_files') IS NOT NULL AS resource_files_present,
                (SELECT count(*)::integer FROM drizzle.__drizzle_migrations) AS migration_count,
                (SELECT hash::text FROM drizzle.__drizzle_migrations ORDER BY created_at DESC, id DESC LIMIT 1) AS migration_hash",
    )
    .bind(&challenge)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|_| Fault)?;
    transaction.commit().await.map_err(|_| Fault)?;

    let preview = peer::is_preview(env);
    let peer_origin = peer::runtime_origin(env);
    let mut staging_runtime = Value::Null;
    if settings.var("FORGE_ENVIRONMENT") == Some("staging") {
        let origin = peer_origin
            .clone()
            .unwrap_or_else(|| Staging::runtime_origin().to_owned());
        let url = Url::parse(&origin)
            .and_then(|o| {
                o.join(if preview {
                    "/health/ready"
                } else {
                    "/eve/v1/health"
                })
            })
            .map_err(|_| Fault)?;
        let response =
            peer::send_with_identity(env, &*settings.transport, Outbound::new("GET", url, 10_000))
                .await?;
        if !response.ok() || !response.json_content() {
            return Err(Fault);
        }
        let health: Value = serde_json::from_slice(&response.body).map_err(|_| Fault)?;
        let ready = if preview {
            health["code"] == "READY"
        } else {
            health["ok"] == json!(true) && health["status"] == "ready"
        };
        if !ready {
            return Err(Fault);
        }
        staging_runtime = json!({"origin": origin, "health": health});
    }
    let database_url = Url::parse(settings.var("DATABASE_URL").ok_or(Fault)?).map_err(|_| Fault)?;
    let runtime_origin = match &peer_origin {
        Some(origin) => Some(
            Url::parse(origin)
                .map_err(|_| Fault)?
                .origin()
                .ascii_serialization(),
        ),
        None => None,
    };
    let private = config::file_storage(env).0 == "vercel-private";
    Ok(json!({
        "checkedAt": time::iso(settings.now()),
        "deployment": {
            "id": settings.var("VERCEL_DEPLOYMENT_ID"),
            "url": settings.var("VERCEL_URL"),
            "region": settings.var("VERCEL_REGION"),
            "environment": settings.var("VERCEL_ENV"),
            "gitCommit": settings.var("VERCEL_GIT_COMMIT_SHA"),
            "sourceRevision": settings.var("FORGE_SOURCE_REVISION"),
        },
        "database": {
            "host": monitor::hostname(&database_url),
            "challenge": row.challenge,
            "database": row.database,
            "branch": row.branch,
            "postgres_version": row.postgres_version,
            "transaction_read_only": row.transaction_read_only,
            "artifact_count": row.artifact_count,
            "attachment_count": row.attachment_count,
            "resource_files_present": row.resource_files_present,
            "migration_count": row.migration_count,
            "migration_hash": row.migration_hash,
        },
        "stagingRuntime": staging_runtime,
        "runtimeOrigin": runtime_origin,
        "artifacts": {
            "adapter": if private { "vercel-private" } else { "local-filesystem" },
            "directoryConfigured": settings.var("FORGE_AGENT_ARTIFACT_DIRECTORY").is_some_and(|d| !d.is_empty()),
            "durableBucket": if private { settings.var("BLOB_STORE_ID") } else { None },
        },
    }))
}

pub async fn environment(State(state): State<AppState>, request: Request) -> Response {
    let Some(settings) = super::settings(&state) else {
        return denied();
    };
    let authority = Authority::from_env(
        &settings.env,
        "FORGE_ENVIRONMENT_CHECK_TOKEN_SHA256",
        "FORGE_ENVIRONMENT_CHECK_EXPIRES_AT",
    );
    let pool = database(&state).ok();
    reply(
        probe(request.headers(), authority, settings.now(), |challenge| {
            environment_identity(&settings, pool, challenge)
        })
        .await,
    )
}
