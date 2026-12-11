//! Durable app-side receipts for managed native conversations. The coordinator
//! owns actor authorization, thread locks and public events in the same transaction.
use super::{Run, RunState, Thread};
use crate::{StoreError, database::JournalTransaction};
use forge_core::agents::runtime::{DeliveryReceipt, DrainBoundary, HandoffPlan, IntentReceipt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, types::Json};
use uuid::Uuid;

mod control;
mod inputs;
pub(crate) use control::*;
pub(crate) use inputs::*;

type Tx = JournalTransaction;
type Result<T> = std::result::Result<T, StoreError>;
const SCHEMA: &str = include_str!("schema.sql");
const SCHEMA_MISMATCH: StoreError = StoreError::AgentCoordinator {
    code: "HOSTED_SCHEMA_MISMATCH",
    message: "The hosted delivery schema does not match this server.",
};

/// Explicit operator setup. Application request handling never runs migrations.
///
/// The schema's foreign keys lock the referenced agent tables partway through
/// the transaction, and live agent writes take those tables in other orders.
/// Taking them up front without waiting keeps the migration out of any lock
/// cycle: a busy table rolls the attempt back and the install retries.
pub async fn install(pool: &PgPool) -> Result<()> {
    let mut attempt: u64 = 0;
    loop {
        match install_once(pool).await {
            Err(StoreError::Database(sqlx::Error::Database(e)))
                if e.code().as_deref() == Some("55P03") && attempt < 100 =>
            {
                attempt += 1;
                tokio::time::sleep(std::time::Duration::from_millis(20 * attempt.min(10))).await;
            }
            result => return result,
        }
    }
}
async fn install_once(pool: &PgPool) -> Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(2026112801)")
        .execute(&mut *tx)
        .await?;
    sqlx::raw_sql("CREATE SCHEMA IF NOT EXISTS forge_hosted; CREATE TABLE IF NOT EXISTS forge_hosted.migrations (version integer PRIMARY KEY, digest text NOT NULL)").execute(&mut *tx).await?;
    let observed: Vec<(i32, String)> =
        sqlx::query_as("SELECT version,digest FROM forge_hosted.migrations ORDER BY version")
            .fetch_all(&mut *tx)
            .await?;
    let digest = format!("{:x}", Sha256::digest(SCHEMA.as_bytes()));
    if observed.is_empty() {
        sqlx::query("LOCK TABLE public.agent_threads, public.agent_runs, public.agent_approvals IN SHARE ROW EXCLUSIVE MODE NOWAIT")
            .execute(&mut *tx)
            .await?;
        sqlx::raw_sql(SCHEMA).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO forge_hosted.migrations VALUES (1,$1)")
            .bind(digest)
            .execute(&mut *tx)
            .await?;
    } else if observed != [(1, digest)] {
        return Err(SCHEMA_MISMATCH);
    }
    tx.commit().await?;
    Ok(())
}
pub async fn verify(pool: &PgPool) -> Result<()> {
    let observed: Vec<(i32, String)> =
        sqlx::query_as("SELECT version,digest FROM forge_hosted.migrations ORDER BY version")
            .fetch_all(pool)
            .await?;
    let tables_present:bool=sqlx::query_scalar("SELECT to_regclass('forge_hosted.threads') IS NOT NULL AND to_regclass('forge_hosted.deliveries') IS NOT NULL")
        .fetch_one(pool).await?;
    if !tables_present || observed != [(1, format!("{:x}", Sha256::digest(SCHEMA.as_bytes())))] {
        return Err(SCHEMA_MISMATCH);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub(crate) enum Stage {
    Starting,
    Activating,
    Active,
    Draining,
    Parked,
    Idle,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StartPayload {
    pub message: String,
    pub attachments: Vec<Value>,
}
#[derive(Clone, Debug, sqlx::FromRow)]
pub(crate) struct Current {
    pub thread_id: Uuid,
    pub delivery_id: Uuid,
    pub run_id: Uuid,
    pub epoch: i64,
    pub stage: Stage,
    #[sqlx(json(nullable))]
    pub plan: Option<HandoffPlan>,
    #[sqlx(json(nullable))]
    pub admission: Option<DeliveryReceipt>,
    #[sqlx(json(nullable))]
    pub boundary: Option<DrainBoundary>,
    #[sqlx(json(nullable))]
    pub start: Option<StartPayload>,
    pub deadline_ms: i64,
    pub prior_state: Option<RunState>,
    pub prior_completed_at: Option<chrono::DateTime<chrono::Utc>>,
    pub final_cursor: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, sqlx::FromRow)]
pub(crate) struct Lease {
    pub thread_id: Uuid,
    pub run_id: Uuid,
    pub delivery_id: Uuid,
    pub epoch: i64,
    pub token: Uuid,
}
#[derive(Clone, Debug, sqlx::FromRow)]
pub(crate) struct Input {
    pub id: Uuid,
    pub run_id: Uuid,
    pub request_id: Uuid,
    pub approved: bool,
    #[sqlx(json(nullable))]
    pub receipt: Option<IntentReceipt>,
    pub handoff_id: Option<Uuid>,
}
#[derive(Clone, Debug, sqlx::FromRow)]
pub(crate) struct Subscription {
    pub run_id: Uuid,
    pub first_sequence: i32,
    pub final_sequence: Option<i32>,
    pub acknowledged: bool,
}

/// Legacy deployments may read their existing threads before the optional native
/// protocol is configured. Once installed, query errors must propagate.
async fn installed(tx: &mut Tx) -> Result<bool> {
    Ok(
        sqlx::query_scalar("SELECT to_regnamespace('forge_hosted') IS NOT NULL")
            .fetch_one(&mut **tx)
            .await?,
    )
}
pub(crate) async fn pinned(tx: &mut Tx, thread: Uuid) -> Result<bool> {
    if !installed(tx).await? {
        return Ok(false);
    }
    Ok(
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM forge_hosted.threads WHERE thread_id=$1)")
            .bind(thread)
            .fetch_one(&mut **tx)
            .await?,
    )
}
pub(crate) async fn load(tx: &mut Tx, thread: Uuid) -> Result<Option<Current>> {
    Ok(
        sqlx::query_as("SELECT * FROM forge_hosted.threads WHERE thread_id=$1")
            .bind(thread)
            .fetch_optional(&mut **tx)
            .await?,
    )
}
pub(crate) async fn subscription(
    tx: &mut Tx,
    thread: Uuid,
    id: Uuid,
) -> Result<Option<Subscription>> {
    Ok(sqlx::query_as("SELECT run_id,first_sequence,final_sequence,acknowledged FROM forge_hosted.deliveries WHERE thread_id=$1 AND id=$2")
        .bind(thread)
        .bind(id)
        .fetch_optional(&mut **tx).await?)
}
fn affected(rows: u64) -> Result<()> {
    if rows == 1 {
        Ok(())
    } else {
        Err(StoreError::Conflict)
    }
}

/// Only pinned Eve threads use the effective delivery owner. Local sessions keep
/// the state of the most recently created run supplied by the public thread store.
pub(crate) async fn project_threads(tx: &mut Tx, threads: &mut [Thread]) -> Result<()> {
    let ids: Vec<_> = threads
        .iter()
        .filter(|t| t.runtime_kind == super::Runtime::Eve)
        .map(|t| t.id)
        .collect();
    if ids.is_empty() || !installed(tx).await? {
        return Ok(());
    }
    let states: Vec<(Uuid,RunState)> = sqlx::query_as(
        "SELECT c.thread_id,r.state FROM forge_hosted.threads c JOIN public.agent_runs r ON r.id=c.run_id WHERE c.thread_id=ANY($1)"
    ).bind(&ids).fetch_all(&mut **tx).await?;
    let states: std::collections::HashMap<_, _> = states.into_iter().collect();
    for thread in threads {
        if let Some(state) = states.get(&thread.id) {
            thread.last_run_state = Some(*state);
        }
    }
    Ok(())
}

/// Start's stable identity survives expiry, allowing a later authenticated
/// client to fence an unadmitted Start or recover its already-admitted stream.
pub(crate) async fn redact_expired_starts(
    db: &crate::Database,
    before_ms: i64,
    limit: i32,
) -> Result<usize> {
    let mut tx = db.begin().await?;
    if !installed(&mut tx).await? {
        return Ok(0);
    }
    let removed = sqlx::query(
        r#"
        WITH expired AS (
            SELECT thread_id FROM forge_hosted.threads
            WHERE stage='starting' AND start IS NOT NULL AND deadline_ms <= $1
              AND deadline_ms <= floor(extract(epoch FROM clock_timestamp())*1000)
            ORDER BY deadline_ms, thread_id LIMIT $2 FOR UPDATE SKIP LOCKED
        )
        UPDATE forge_hosted.threads c SET start=NULL FROM expired e WHERE c.thread_id=e.thread_id
        "#,
    )
    .bind(before_ms)
    .bind(limit)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    usize::try_from(removed).map_err(|_| StoreError::InvalidInput)
}

#[cfg(test)]
mod tests;
