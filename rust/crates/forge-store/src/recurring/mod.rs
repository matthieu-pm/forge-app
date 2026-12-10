//! Gated recurring issue schedules: authoring, canonical first generation and
//! durable occurrence jobs. Mirrors the source's `recurring-issues` module.
mod jobs;
mod occurrences;

pub use jobs::{Generation, KIND, dispatch, run};

use crate::{
    Database, StoreError,
    authority::current_actor as command_actor,
    commands::{self, Command, CommandHandler, CommandResult},
    issues, resource_policy as policy,
};
use async_trait::async_trait;
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use forge_core::{
    actor::{Actor, ApiScope, Authentication},
    features::ProductFeature,
    recurrence::{self, Schedule},
    templates as contract,
};
use occurrences::{date_was_settled, generate, record_skipped, reserve};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

pub(crate) const SCOPES: [ApiScope; 4] = [
    ApiScope::IssuesRead,
    ApiScope::IssuesWrite,
    ApiScope::ProjectsRead,
    ApiScope::TeamsRead,
];
const SCHEDULE: &str = "id,workspace_id,created_by_user_id,payload::text payload,state,activated_at,next_index,next_at,last_reason,skipped_count,created_at,updated_at";

#[derive(FromRow, Clone)]
pub(crate) struct ScheduleRow {
    pub id: Uuid,
    pub workspace_id: String,
    pub created_by_user_id: String,
    pub payload: String,
    pub state: String,
    pub activated_at: Option<DateTime<Utc>>,
    pub next_index: i32,
    pub next_at: Option<DateTime<Utc>>,
    pub last_reason: Option<String>,
    pub skipped_count: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}
impl ScheduleRow {
    pub(crate) fn payload(&self) -> Result<Value, StoreError> {
        forge_core::json::parse(&self.payload).map_err(|_| StoreError::InvalidInput)
    }
}

pub(crate) fn calendar(payload: &Value) -> Result<Schedule, StoreError> {
    Schedule::from_value(payload).map_err(|_| StoreError::InvalidInput)
}
fn index(value: i32) -> Result<u64, StoreError> {
    u64::try_from(value).map_err(|_| StoreError::InvalidInput)
}
fn cursor(value: u64) -> Result<i32, StoreError> {
    i32::try_from(value).map_err(|_| StoreError::InvalidInput)
}
fn stamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}
fn rejected(message: &str) -> StoreError {
    StoreError::TemplateApplication(message.into())
}
fn feature(db: &Database, actor: &Actor) -> Result<(), StoreError> {
    if db.feature_enabled(ProductFeature::RecurringIssues, &actor.workspace_id) {
        Ok(())
    } else {
        Err(StoreError::Forbidden)
    }
}

/// The schedule owner's live authority for one active schedule. Callers check
/// the recurring-issues rollout through their `Database` before building it.
pub(crate) async fn current_actor(
    c: &mut PgConnection,
    actor: &Actor,
    schedule: &str,
) -> Result<Actor, StoreError> {
    let schedule: Uuid = schedule.parse().map_err(|_| StoreError::Forbidden)?;
    let team: Uuid = sqlx::query_scalar("SELECT team_id FROM team_recurring_issues WHERE id=$1 AND workspace_id=$2 AND created_by_user_id=$3 AND state='active' FOR SHARE")
        .bind(schedule)
        .bind(&actor.workspace_id)
        .bind(&actor.user_id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(StoreError::Forbidden)?;
    let role: String = sqlx::query_scalar(
        "SELECT role FROM member WHERE organization_id=$1 AND user_id=$2 FOR SHARE",
    )
    .bind(&actor.workspace_id)
    .bind(&actor.user_id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or(StoreError::Forbidden)?;
    let current = Actor {
        workspace_role: role,
        scopes: Some(SCOPES.to_vec()),
        loop_scope: None,
        ..actor.clone()
    };
    issues::require_issue_team(c, &current, team).await?;
    Ok(current)
}

pub(crate) fn schedule_actor(schedule: &ScheduleRow, owner: &str) -> Actor {
    Actor {
        user_id: owner.into(),
        workspace_id: schedule.workspace_id.clone(),
        workspace_role: String::new(),
        authentication: Authentication::Recurring {
            schedule_id: schedule.id.to_string(),
        },
        scopes: Some(SCOPES.to_vec()),
        loop_scope: None,
    }
}

#[derive(FromRow)]
struct Team {
    id: Uuid,
    timezone: String,
}
async fn scope(
    c: &mut PgConnection,
    actor: &Actor,
    slug: &str,
    write: bool,
) -> Result<Team, StoreError> {
    if write
        && (!matches!(actor.authentication, Authentication::Session { .. })
            || !actor.can_manage_teams())
    {
        return Err(StoreError::Forbidden);
    }
    Ok(sqlx::query_as(&format!(
        "SELECT t.id,t.timezone FROM teams t WHERE t.slug=$4 AND t.workspace_id=$1 AND {} FOR SHARE OF t",
        policy::readable_team(actor, "t.id")
    ))
    .bind(&actor.workspace_id)
    .bind(policy::privileged(actor))
    .bind(&actor.user_id)
    .bind(slug)
    .fetch_optional(&mut *c)
    .await?
    .ok_or(StoreError::Forbidden)?)
}
async fn lock_workspace(c: &mut PgConnection, workspace: &str) -> Result<(), StoreError> {
    sqlx::query("SELECT id FROM organization WHERE id=$1 FOR NO KEY UPDATE")
        .bind(workspace)
        .execute(&mut *c)
        .await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,4040))")
        .bind(workspace)
        .execute(&mut *c)
        .await?;
    Ok(())
}
async fn clock(c: &mut PgConnection) -> Result<DateTime<Utc>, StoreError> {
    // The source reads clock_timestamp() into a millisecond JavaScript Date.
    Ok(
        sqlx::query_scalar("SELECT date_trunc('milliseconds',clock_timestamp())")
            .fetch_one(c)
            .await?,
    )
}

/// Team schedules with their generation cursor and the ten latest events.
pub async fn load(db: &Database, actor: &Actor, input: Value) -> Result<Value, StoreError> {
    let input = contract::scope(input, true).map_err(|_| StoreError::InvalidInput)?;
    feature(db, actor)?;
    let mut tx = db.begin().await?;
    let actor = command_actor(&mut tx, actor).await?;
    let team = scope(
        &mut tx,
        &actor,
        input["slug"].as_str().unwrap_or_default(),
        false,
    )
    .await?;
    let records: Vec<ScheduleRow> = sqlx::query_as(&format!("SELECT {SCHEDULE} FROM team_recurring_issues WHERE workspace_id=$1 AND team_id=$2 AND state<>'deleted' ORDER BY created_at DESC"))
        .bind(&actor.workspace_id)
        .bind(team.id)
        .fetch_all(&mut *tx)
        .await?;
    let mut result = vec![];
    for record in records {
        let events: Vec<(String, Option<String>, Option<String>, i32)> = sqlx::query_as("SELECT reason,from_date,to_date,count FROM recurring_issue_events WHERE schedule_id=$1 ORDER BY created_at DESC LIMIT 10")
            .bind(record.id)
            .fetch_all(&mut *tx)
            .await?;
        result.push(json!({
            "id": record.id,
            "payload": record.payload()?,
            "createdAt": stamp(record.created_at),
            "updatedAt": stamp(record.updated_at),
            "state": record.state,
            "ownerId": record.created_by_user_id,
            "nextAt": record.next_at.map(stamp),
            "lastReason": record.last_reason,
            "skippedCount": record.skipped_count,
            "recentEvents": events.into_iter().map(|(reason, from, to, count)| json!({"reason":reason,"fromDate":from,"toDate":to,"count":count})).collect::<Vec<_>>(),
        }));
    }
    tx.commit().await?;
    Ok(json!(result))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Saved {
    id: Uuid,
}

struct Save<'a> {
    db: &'a Database,
    input: &'a Value,
}

impl Save<'_> {
    fn slug(&self) -> &str {
        self.input["slug"].as_str().unwrap_or_default()
    }
}

/// Only these errors become editor messages; anything else aborts the save.
fn validation(error: StoreError) -> StoreError {
    match error {
        StoreError::Forbidden
        | StoreError::TemplateApplication(_)
        | StoreError::Template(_)
        | StoreError::InvalidInput
        | StoreError::IssueValidation(_)
        | StoreError::IssueRejected(_) => StoreError::TemplateApplication(error.to_string()),
        other => other,
    }
}

#[async_trait]
impl CommandHandler for Save<'_> {
    type Output = Saved;
    async fn authorize(
        &self,
        c: &mut PgConnection,
        actor: &Actor,
        _: Option<&Saved>,
    ) -> Result<(), StoreError> {
        scope(c, actor, self.slug(), true).await?;
        Ok(())
    }
    async fn run(
        &self,
        c: &mut PgConnection,
        current: &Actor,
    ) -> Result<CommandResult<Saved>, StoreError> {
        let input = self.input;
        lock_workspace(c, &current.workspace_id).await?;
        let team = scope(c, current, self.slug(), true).await?;
        let existing: Option<ScheduleRow> = match input.get("id") {
            Some(id) => Some(
                sqlx::query_as(&format!("SELECT {SCHEDULE} FROM team_recurring_issues WHERE id=$1::uuid AND workspace_id=$2 AND team_id=$3 AND state<>'deleted' FOR UPDATE"))
                    .bind(id.as_str().unwrap_or_default())
                    .bind(&current.workspace_id)
                    .bind(team.id)
                    .fetch_optional(&mut *c)
                    .await?
                    .ok_or(StoreError::Forbidden)?,
            ),
            None => None,
        };
        let previous = existing.as_ref().map(ScheduleRow::payload).transpose()?;
        if let Some(existing) = &existing
            && input["updatedAt"].as_str() != Some(stamp(existing.updated_at).as_str())
        {
            return Err(rejected(
                "This recurring issue changed in another window. Reload before saving.",
            ));
        }
        let now = clock(c).await?;
        let mut payload = input["payload"].clone();
        if payload.get("timezone").is_none() {
            payload["timezone"] = previous
                .as_ref()
                .and_then(|p| p.get("timezone").cloned())
                .unwrap_or_else(|| json!(team.timezone));
        }
        if payload.get("generationTime").is_none() {
            payload["generationTime"] = json!("09:00");
        }
        if payload["properties"]["teamIds"] != json!([team.id]) {
            return Err(StoreError::Forbidden);
        }
        let enabled = input["enabled"]
            .as_bool()
            .unwrap_or_else(|| existing.as_ref().is_none_or(|e| e.state == "active"));
        let owner = if input["takeOwnership"] == true {
            current.user_id.clone()
        } else {
            existing
                .as_ref()
                .map_or_else(|| current.user_id.clone(), |e| e.created_by_user_id.clone())
        };
        let mut skipped = existing.as_ref().map_or(0, |e| e.skipped_count);
        let changed = previous.as_ref().is_some_and(|old| {
            ["firstDue", "interval", "unit", "timezone", "generationTime"]
                .iter()
                .any(|key| payload.get(*key) != old.get(*key))
        });
        let resuming = existing
            .as_ref()
            .is_some_and(|e| enabled && e.state != "active");
        let activated = existing.as_ref().and_then(|e| e.activated_at);
        let reset = activated.is_none() || changed || resuming;
        let schedule = calendar(&payload)?;
        let mut next = match &existing {
            Some(e) if !reset => index(e.next_index)?,
            _ => recurrence::next_index(
                &schedule,
                now,
                if activated.is_some() && changed { 0 } else { 1 },
            )
            .map_err(|_| StoreError::InvalidInput)?,
        };
        if let (Some(existing), Some(old), Some(_)) = (&existing, &previous, activated)
            && reset
        {
            let end = recurrence::next_index(&calendar(old)?, now, index(existing.next_index)?)
                .map_err(|_| StoreError::InvalidInput)?;
            skipped += record_skipped(
                c,
                existing,
                if resuming {
                    "disabled-period"
                } else {
                    "schedule-edited"
                },
                i64::from(existing.next_index),
                end as i64 - 1,
                old,
            )
            .await?;
            while date_was_settled(
                c,
                existing.id,
                &recurrence::date(&schedule, next).map_err(|_| StoreError::InvalidInput)?,
            )
            .await?
            {
                next += 1;
            }
        }
        let next_at = if enabled {
            Some(recurrence::occurrence_at(&schedule, next).map_err(|_| StoreError::InvalidInput)?)
        } else {
            None
        };
        let state = if enabled { "active" } else { "disabled" };
        let schedule_row: ScheduleRow = match &existing {
            Some(existing) => {
                let revision = now.max(existing.updated_at + Duration::milliseconds(1));
                sqlx::query_as(&format!("UPDATE team_recurring_issues SET payload=$2,state=$3,created_by_user_id=$4,activated_at=$5,next_index=$6,next_at=$7,updated_at=$8,skipped_count=$9,last_reason=NULL WHERE id=$1 RETURNING {SCHEDULE}"))
                    .bind(existing.id)
                    .bind(&payload)
                    .bind(state)
                    .bind(&owner)
                    .bind(if enabled { Some(activated.unwrap_or(now)) } else { activated })
                    .bind(cursor(next)?)
                    .bind(next_at)
                    .bind(revision)
                    .bind(skipped)
                    .fetch_one(&mut *c)
                    .await?
            }
            None => sqlx::query_as(&format!("INSERT INTO team_recurring_issues(workspace_id,team_id,created_by_user_id,payload,state,activated_at,next_index,next_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) RETURNING {SCHEDULE}"))
                .bind(&current.workspace_id)
                .bind(team.id)
                .bind(&owner)
                .bind(&payload)
                .bind(state)
                .bind(enabled.then_some(now))
                .bind(cursor(next)?)
                .bind(next_at)
                .fetch_one(&mut *c)
                .await?,
        };
        if !enabled {
            let mut dates: Vec<String> = sqlx::query_scalar("UPDATE recurring_issue_occurrences SET state='skipped',reason='schedule-disabled' WHERE schedule_id=$1 AND state='pending' RETURNING due_date")
                .bind(schedule_row.id)
                .fetch_all(&mut *c)
                .await?;
            dates.sort();
            let count = i32::try_from(dates.len()).map_err(|_| StoreError::InvalidInput)?;
            sqlx::query("INSERT INTO recurring_issue_events(workspace_id,schedule_id,reason,count,from_date,to_date) VALUES($1,$2,'schedule-disabled',$3,$4,$5)")
                .bind(&current.workspace_id)
                .bind(schedule_row.id)
                .bind(count)
                .bind(dates.first())
                .bind(dates.last())
                .execute(&mut *c)
                .await?;
            skipped += count;
            set_skipped(c, schedule_row.id, skipped).await?;
        }
        if enabled && activated.is_none() {
            let first = reserve(c, &schedule_row, 0).await?;
            generate(self.db, c, &schedule_actor(&schedule_row, &owner), &first)
                .await
                .map_err(validation)?;
            skipped += record_skipped(
                c,
                &schedule_row,
                "before-activation",
                1,
                next as i64 - 1,
                &payload,
            )
            .await?;
            set_skipped(c, schedule_row.id, skipped).await?;
        }
        Ok(CommandResult {
            value: Saved {
                id: schedule_row.id,
            },
            resource_type: "recurring-schedule".into(),
            resource_id: schedule_row.id.to_string(),
            events: vec![],
        })
    }
}
async fn set_skipped(c: &mut PgConnection, id: Uuid, skipped: i32) -> Result<(), StoreError> {
    sqlx::query("UPDATE team_recurring_issues SET skipped_count=$2 WHERE id=$1")
        .bind(id)
        .bind(skipped)
        .execute(c)
        .await?;
    Ok(())
}

/// Saves a schedule through `recurring.save@1`. Editor-facing validation
/// failures are `StoreError::TemplateApplication` messages.
pub async fn save(db: &Database, actor: &Actor, input: Value) -> Result<Value, StoreError> {
    let input = contract::save(input, true).map_err(|_| StoreError::InvalidInput)?;
    feature(db, actor)?;
    let key = input["commandKey"].as_str().unwrap_or_default().to_owned();
    let result = commands::execute(
        db,
        actor,
        Command {
            key: &key,
            operation: "recurring.save@1",
            input: &input,
            status: 200,
        },
        &Save { db, input: &input },
    )
    .await?;
    Ok(json!(result.value))
}

/// Soft-deletes a schedule at the caller's revision and skips pending work.
pub async fn delete(db: &Database, actor: &Actor, input: Value) -> Result<Value, StoreError> {
    let input = contract::delete(input, true).map_err(|_| StoreError::InvalidInput)?;
    feature(db, actor)?;
    let mut tx = db.begin().await?;
    let actor = command_actor(&mut tx, actor).await?;
    lock_workspace(&mut tx, &actor.workspace_id).await?;
    let team = scope(
        &mut tx,
        &actor,
        input["slug"].as_str().unwrap_or_default(),
        true,
    )
    .await?;
    let updated_at = DateTime::parse_from_rfc3339(input["updatedAt"].as_str().unwrap_or_default())
        .map_err(|_| StoreError::InvalidInput)?;
    tx.prepare().await?;
    let id: Uuid = sqlx::query_scalar("UPDATE team_recurring_issues SET state='deleted',next_at=NULL,updated_at=date_trunc('milliseconds',clock_timestamp()),last_reason='schedule-deleted' WHERE id=$1::uuid AND workspace_id=$2 AND team_id=$3 AND updated_at=$4 AND state<>'deleted' RETURNING id")
        .bind(input["id"].as_str().unwrap_or_default())
        .bind(&actor.workspace_id)
        .bind(team.id)
        .bind(updated_at)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(StoreError::TemplateConflict)?;
    sqlx::query("UPDATE recurring_issue_occurrences SET state='skipped',reason='schedule-deleted' WHERE schedule_id=$1 AND state='pending'")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(json!({"ok":true}))
}
