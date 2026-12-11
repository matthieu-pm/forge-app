//! `/api/internal/database-release-rehearsal` (FOR-28): staging-only,
//! expiring, run-bound access to one version's real SQL inside the reviewed
//! isolated identity.
use super::{Identity, Settings, denied, probe, reply};
use crate::state::AppState;
use axum::{
    extract::{Request, State},
    http::Method,
    response::Response,
};
use forge_core::operations::Fault;
use forge_core::{
    deployment,
    operations::{check::Authority, peer::Staging, rehearsal},
};
use serde_json::{Map, Value, json};
use sqlx::{Connection, PgConnection, Row};

/// `verifyIsolatedTestIdentity`: must succeed before any fixture write.
async fn verify_identity(connection: &mut PgConnection, identity: &Identity) -> Result<(), Fault> {
    let (database, branch): (String, Option<String>) = sqlx::query_as(
        "SELECT current_database()::text AS database,current_setting('neon.branch_id',true) AS branch",
    )
    .fetch_one(&mut *connection)
    .await
    .map_err(|_| Fault)?;
    if database != identity.0 || branch.as_deref() != Some(identity.1.as_str()) {
        return Err(Fault);
    }
    Ok(())
}

/// `useRehearsalApplication`: version-specific SQL under a shared migration
/// fence so retirement and DDL drain in-flight readers first.
pub async fn use_application(
    connection: &mut PgConnection,
    identity: &Identity,
    run_id: &str,
    version: &str,
    input: &rehearsal::Input,
) -> Result<Value, Fault> {
    let schema = rehearsal::schema(run_id).map_err(|_| Fault)?;
    let id = rehearsal::validate(version, input).map_err(|_| Fault)?;
    verify_identity(connection, identity).await?;
    let mut transaction = connection.begin().await.map_err(|_| Fault)?;
    for statement in [
        "SET LOCAL lock_timeout='5s'",
        "SET LOCAL statement_timeout='30s'",
    ] {
        sqlx::query(statement)
            .execute(&mut *transaction)
            .await
            .map_err(|_| Fault)?;
    }
    sqlx::query("SELECT pg_advisory_xact_lock_shared($1)")
        .bind(rehearsal::MIGRATION_LOCK_ID)
        .execute(&mut *transaction)
        .await
        .map_err(|_| Fault)?;
    let enabled: Option<bool> = sqlx::query_scalar(&format!(
        "SELECT enabled FROM {schema}.releases WHERE version=$1"
    ))
    .bind(version)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|_| Fault)?;
    if enabled != Some(true) {
        return Err(Fault);
    }
    if let Some(value) = &input.value {
        let column = rehearsal::column(version);
        sqlx::query(&format!(
            "INSERT INTO {schema}.records(id,{column}) VALUES($1,$2) ON CONFLICT(id) DO UPDATE SET {column}=EXCLUDED.{column}"
        ))
        .bind(id)
        .bind(value)
        .execute(&mut *transaction)
        .await
        .map_err(|_| Fault)?;
    }
    let expression = rehearsal::expression(version);
    let row = sqlx::query(&format!(
        "SELECT id,{expression} AS value FROM {schema}.records WHERE id=$1"
    ))
    .bind(id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|_| Fault)?
    .ok_or(Fault)?;
    let stored: i32 = row.try_get("id").map_err(|_| Fault)?;
    let value: Option<String> = row.try_get("value").map_err(|_| Fault)?;
    let value = value.ok_or(Fault)?;
    transaction.commit().await.map_err(|_| Fault)?;
    Ok(json!({"version": version, "id": stored, "value": value}))
}

fn identity(settings: &Settings) -> Identity {
    settings.rehearsal_identity.clone().unwrap_or_else(|| {
        let (branch, database) = Staging::database(false);
        (database.to_owned(), branch.to_owned())
    })
}

pub async fn route(State(state): State<AppState>, request: Request) -> Response {
    let Some(settings) = super::settings(&state) else {
        return denied();
    };
    let (settings, state): (&Settings, &AppState) = (&settings, &state);
    let now = settings.now();
    if !rehearsal::enabled(&settings.env, now) {
        return denied();
    }
    let run_id = settings
        .var("FORGE_DB_REHEARSAL_RUN_ID")
        .unwrap_or("")
        .to_owned();
    let version = settings
        .var("FORGE_DB_REHEARSAL_VERSION")
        .unwrap_or("")
        .to_owned();
    let authority = Authority::from_env(
        &settings.env,
        "FORGE_DB_REHEARSAL_TOKEN_SHA256",
        "FORGE_DB_REHEARSAL_EXPIRES_AT",
    );
    let method = request.method().clone();
    let query = request.uri().query().unwrap_or("").to_owned();
    reply(
        probe(request.headers(), authority, now, |challenge| async move {
            let parameter = |name: &str| {
                url::form_urlencoded::parse(query.as_bytes())
                    .find(|(key, _)| key == name)
                    .map(|(_, value)| value.into_owned())
            };
            let input = rehearsal::Input {
                id: rehearsal::js_number(parameter("id").as_deref()),
                value: parameter("value"),
            };
            if !(method == Method::GET || method == Method::POST)
                || (method == Method::GET && input.value.is_some())
            {
                return Err(Fault);
            }
            deployment::validate(&settings.env, "web").map_err(|_| Fault)?;
            let pool = state.pool.as_ref().ok_or(Fault)?.pool().clone();
            let mut connection = pool.acquire().await.map_err(|_| Fault)?;
            let result = use_application(
                &mut connection,
                &identity(settings),
                &run_id,
                &version,
                &input,
            )
            .await?;
            let mut reply = Map::new();
            reply.insert("challenge".into(), json!(challenge));
            for (key, name) in [
                ("sourceRevision", "FORGE_SOURCE_REVISION"),
                ("deploymentId", "VERCEL_DEPLOYMENT_ID"),
            ] {
                if let Some(value) = settings.var(name) {
                    reply.insert(key.into(), json!(value));
                }
            }
            reply.insert("runId".into(), json!(run_id));
            reply.insert("result".into(), result);
            Ok(Value::Object(reply))
        })
        .await,
    )
}
