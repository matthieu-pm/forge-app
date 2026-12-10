//! Recurring occurrence dispatch and generation jobs, ported from the source's
//! `recurring-jobs.server.ts`.
use super::{
    SCHEDULE, ScheduleRow, calendar, clock, index, lock_workspace,
    occurrences::{OCCURRENCE, Occurrence, generate, record_skipped, reserve},
    schedule_actor,
};
use crate::{
    Database, StoreError,
    jobs::{
        Code, Enqueue, Error, JobStore, Lease,
        runner::{self, Handler, RunError},
    },
};
use chrono::{DateTime, Utc};
use forge_core::{features::ProductFeature, recurrence};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use uuid::Uuid;

pub const KIND: &str = "recurring-issue-v1";

fn failed<E>(_: E) -> Error {
    Code::JobFailed.into()
}
fn hash(workspace: &str) -> String {
    format!("{:x}", Sha256::digest(workspace.as_bytes()))
}
fn enabled(db: &Database, workspace: &str) -> bool {
    db.feature_enabled(ProductFeature::RecurringIssues, workspace)
}
fn workspaces(db: &Database) -> Vec<String> {
    db.feature_workspaces(ProductFeature::RecurringIssues)
        .unwrap_or_default()
        .into_iter()
        .filter(|workspace| enabled(db, workspace))
        .collect()
}

async fn advance(db: &Database, id: Uuid, workspace: &str) -> Result<(), StoreError> {
    let mut tx = db.begin().await?;
    sqlx::query("SET LOCAL lock_timeout='5s'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL statement_timeout='30s'")
        .execute(&mut *tx)
        .await?;
    tx.prepare().await?;
    lock_workspace(&mut tx, workspace).await?;
    let schedule: Option<ScheduleRow> = sqlx::query_as(&format!(
        "SELECT {SCHEDULE} FROM team_recurring_issues WHERE id=$1 FOR UPDATE"
    ))
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let now = clock(&mut tx).await?;
    if let Some(schedule) = schedule
        && schedule.state == "active"
        && schedule.next_at.is_some_and(|at| at <= now)
        && enabled(db, &schedule.workspace_id)
    {
        let payload = schedule.payload()?;
        let cadence = calendar(&payload)?;
        let next = recurrence::next_index(&cadence, now, index(schedule.next_index)?)
            .map_err(|_| StoreError::InvalidInput)?;
        let skipped = record_skipped(
            &mut tx,
            &schedule,
            "downtime-latest-only",
            i64::from(schedule.next_index),
            next as i64 - 2,
            &payload,
        )
        .await?;
        reserve(&mut tx, &schedule, next - 1).await?;
        sqlx::query("UPDATE team_recurring_issues SET next_index=$2,next_at=$3,skipped_count=$4,last_reason=$5 WHERE id=$1")
            .bind(schedule.id)
            .bind(super::cursor(next)?)
            .bind(recurrence::occurrence_at(&cadence, next).map_err(|_| StoreError::InvalidInput)?)
            .bind(schedule.skipped_count + skipped)
            .bind(if skipped > 0 { Some("downtime-latest-only".to_owned()) } else { schedule.last_reason.clone() })
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

/// Advances due schedules (latest occurrence only after downtime) and enqueues
/// one job per pending occurrence in enabled workspaces.
pub async fn dispatch(db: &Database, store: &JobStore) -> Result<u64, StoreError> {
    let workspaces = workspaces(db);
    if workspaces.is_empty() {
        return Ok(0);
    }
    let candidates: Vec<(Uuid, String)> = sqlx::query_as("SELECT id,workspace_id FROM team_recurring_issues WHERE workspace_id=ANY($1::text[]) AND state='active' AND next_at<=clock_timestamp() ORDER BY next_at,id LIMIT 100")
        .bind(&workspaces)
        .fetch_all(db.pool())
        .await?;
    for (id, workspace) in candidates {
        if enabled(db, &workspace) {
            advance(db, id, &workspace).await?;
        }
    }
    let pending: Vec<(Uuid, String, DateTime<Utc>)> = sqlx::query_as("SELECT id,workspace_id,scheduled_at FROM recurring_issue_occurrences WHERE workspace_id=ANY($1::text[]) AND state='pending' AND job_id IS NULL ORDER BY created_at,id LIMIT 100")
        .bind(&workspaces)
        .fetch_all(db.pool())
        .await?;
    let mut dispatched = 0;
    for (id, workspace, scheduled_at) in pending {
        if !enabled(db, &workspace) {
            continue;
        }
        let job = store
            .enqueue(&Enqueue {
                kind: KIND.into(),
                scope: hash(&workspace),
                identity: id.to_string(),
                input: json!({"occurrenceId": id, "workspaceId": workspace}),
                scheduled_at,
                max_attempts: 5,
            })
            .await?;
        let mut tx = db.begin().await?;
        tx.prepare().await?;
        sqlx::query(
            "UPDATE recurring_issue_occurrences SET job_id=$2 WHERE id=$1 AND job_id IS NULL",
        )
        .bind(id)
        .bind(job)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        dispatched += 1;
    }
    Ok(dispatched)
}

fn input(lease: &Lease) -> Result<(Uuid, String), Error> {
    let object = lease
        .input
        .as_object()
        .filter(|o| o.len() == 2)
        .ok_or(Error::permanent(Code::InvalidInput))?;
    let occurrence = object
        .get("occurrenceId")
        .and_then(Value::as_str)
        .filter(|id| id.len() == 36)
        .and_then(|id| id.parse().ok())
        .ok_or(Error::permanent(Code::InvalidInput))?;
    let workspace = object
        .get("workspaceId")
        .and_then(Value::as_str)
        .filter(|w| !w.is_empty())
        .ok_or(Error::permanent(Code::InvalidInput))?;
    Ok((occurrence, workspace.to_owned()))
}

/// Errors the source converts into a paused schedule instead of a retry.
fn pause_reason(error: &StoreError) -> Option<&'static str> {
    match error {
        StoreError::Forbidden => Some("owner-access-lost"),
        StoreError::TemplateApplication(_)
        | StoreError::Template(_)
        | StoreError::InvalidInput
        | StoreError::IssueValidation(_)
        | StoreError::IssueRejected(_) => Some("template-invalid"),
        _ => None,
    }
}

async fn pause(
    tx: &mut PgConnection,
    schedule: &ScheduleRow,
    reason: &str,
) -> Result<(), StoreError> {
    sqlx::query("UPDATE team_recurring_issues SET state='paused',next_at=NULL,last_reason=$2,updated_at=clock_timestamp() WHERE id=$1")
        .bind(schedule.id)
        .bind(reason)
        .execute(&mut *tx)
        .await?;
    let mut dates: Vec<String> = sqlx::query_scalar("UPDATE recurring_issue_occurrences SET state='skipped',reason=$2 WHERE schedule_id=$1 AND state='pending' RETURNING due_date")
        .bind(schedule.id)
        .bind(reason)
        .fetch_all(&mut *tx)
        .await?;
    dates.sort();
    let count = i32::try_from(dates.len()).map_err(|_| StoreError::InvalidInput)?;
    sqlx::query("INSERT INTO recurring_issue_events(workspace_id,schedule_id,reason,count,from_date,to_date) VALUES($1,$2,$3,$4,$5,$6)")
        .bind(&schedule.workspace_id)
        .bind(schedule.id)
        .bind(reason)
        .bind(count)
        .bind(dates.first())
        .bind(dates.last())
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE team_recurring_issues SET skipped_count=$2 WHERE id=$1")
        .bind(schedule.id)
        .bind(schedule.skipped_count + count)
        .execute(&mut *tx)
        .await?;
    Ok(())
}

async fn step(
    db: &Database,
    tx: &mut PgConnection,
    occurrence: Uuid,
    workspace: &str,
) -> Result<Value, RunError> {
    let store = |e: StoreError| RunError::from(failed(e));
    lock_workspace(tx, workspace).await.map_err(store)?;
    let target: Option<Occurrence> = sqlx::query_as(&format!(
        "SELECT {OCCURRENCE} FROM recurring_issue_occurrences WHERE id=$1 AND workspace_id=$2"
    ))
    .bind(occurrence)
    .bind(workspace)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?;
    let Some(target) = target.filter(|o| o.state == "pending") else {
        return Ok(json!({"state":"settled"}));
    };
    let schedule: Option<ScheduleRow> = sqlx::query_as(&format!(
        "SELECT {SCHEDULE} FROM team_recurring_issues WHERE id=$1 FOR UPDATE"
    ))
    .bind(target.schedule_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?;
    if !enabled(db, workspace) {
        return Err(RunError::Deferred);
    }
    let Some(schedule) = schedule.filter(|s| s.state == "active") else {
        sqlx::query("UPDATE recurring_issue_occurrences SET state='skipped',reason='schedule-inactive' WHERE id=$1")
            .bind(target.id)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        return Ok(json!({"state":"skipped"}));
    };
    sqlx::query("SAVEPOINT recurring_generation")
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    let actor = schedule_actor(&schedule, &schedule.created_by_user_id);
    match generate(db, tx, &actor, &target).await {
        Ok(issue) => {
            sqlx::query("RELEASE SAVEPOINT recurring_generation")
                .execute(&mut *tx)
                .await
                .map_err(failed)?;
            Ok(json!({"state":"created","issueId":issue}))
        }
        Err(error) => {
            let reason = pause_reason(&error).ok_or_else(|| store(error))?;
            sqlx::query("ROLLBACK TO SAVEPOINT recurring_generation")
                .execute(&mut *tx)
                .await
                .map_err(failed)?;
            pause(tx, &schedule, reason).await.map_err(store)?;
            Ok(json!({"state":"paused","reason":reason}))
        }
    }
}

pub struct Generation {
    db: Database,
}
impl Generation {
    pub fn new(db: Database) -> Self {
        Self { db }
    }
}
#[async_trait::async_trait]
impl Handler for Generation {
    async fn run(&self, store: &JobStore, lease: &Lease) -> Result<(), RunError> {
        let (occurrence, workspace) = input(lease)?;
        if !enabled(&self.db, &workspace) {
            return Err(RunError::Deferred);
        }
        let db = self.db.clone();
        store
            .sql_step_control::<RunError, _>(lease, "generate", move |tx| {
                Box::pin(async move { step(&db, tx, occurrence, &workspace).await })
            })
            .await?;
        Ok(())
    }
}

/// Dispatches, then runs every due recurring job in enabled workspaces.
/// Fails with `JOB_FAILED` when any job does not complete.
pub async fn run(db: &Database, store: &JobStore) -> Result<Value, StoreError> {
    let dispatched = dispatch(db, store).await?;
    store.reap(Some(KIND), None).await?;
    let scopes: Vec<String> = workspaces(db).iter().map(|w| hash(w)).collect();
    let pending: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM background_jobs WHERE kind=$1 AND scope=ANY($2::text[]) AND state IN ('queued','retry') AND available_at<=clock_timestamp() ORDER BY available_at,id LIMIT 100")
        .bind(KIND)
        .bind(&scopes)
        .fetch_all(db.pool())
        .await?;
    let handler = Generation { db: db.clone() };
    let mut results = vec![];
    for id in pending {
        let result = runner::run_next(store, KIND, &handler, Some(id)).await?;
        if result["state"] != "idle" {
            results.push(result);
        }
    }
    if results.iter().any(|r| r["state"] != "completed") {
        return Err(Error::from(Code::JobFailed).into());
    }
    Ok(json!({"dispatched":dispatched,"results":results}))
}
