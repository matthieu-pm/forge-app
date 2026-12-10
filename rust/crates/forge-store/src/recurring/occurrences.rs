//! Occurrence reservation, skipped ranges and canonical generation, ported
//! from the source's `occurrences.server.ts`.
use super::{ScheduleRow, calendar};
use crate::{
    Database, StoreError,
    commands::{self, Command, CommandHandler, CommandResult},
    issues::IssueOptions,
    template_application::{CanonicalIssue, canonical_issue},
};
use async_trait::async_trait;
use chrono::{DateTime, SecondsFormat, Utc};
use forge_core::{
    actor::Actor,
    canonical::command_input_hash,
    recurrence::{self, Unit},
    templates as contract,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

const SKIPPED_RANGE_REASONS: [&str; 4] = [
    "before-activation",
    "disabled-period",
    "downtime-latest-only",
    "schedule-edited",
];

#[derive(FromRow, Clone)]
pub(crate) struct Occurrence {
    pub id: Uuid,
    pub schedule_id: Uuid,
    pub due_date: String,
    pub snapshot: String,
    pub revision: String,
    pub state: String,
    pub issue_id: Option<Uuid>,
}
pub(crate) const OCCURRENCE: &str =
    "id,schedule_id,due_date,snapshot::text snapshot,revision,state,issue_id";

fn invalid<E>(_: E) -> StoreError {
    StoreError::InvalidInput
}

pub(crate) async fn date_was_skipped(
    c: &mut PgConnection,
    schedule: Uuid,
    date: &str,
) -> Result<bool, StoreError> {
    let ranges: Vec<Option<String>> = sqlx::query_scalar("SELECT calendar::text FROM recurring_issue_events WHERE schedule_id=$1 AND count>0 AND reason=ANY($2::text[]) AND from_date<=$3 AND to_date>=$3")
        .bind(schedule)
        .bind(&SKIPPED_RANGE_REASONS[..])
        .bind(date)
        .fetch_all(&mut *c)
        .await?;
    for calendar in ranges {
        // Older range records lack cadence metadata and remain excluded.
        let Some(calendar) = calendar else {
            return Ok(true);
        };
        let calendar = forge_core::json::parse(&calendar).map_err(invalid)?;
        let index = recurrence::index_on_date(
            calendar["firstDue"].as_str().unwrap_or_default(),
            Unit::parse(calendar["unit"].as_str().unwrap_or_default()).map_err(invalid)?,
            calendar["interval"].as_u64().unwrap_or(0) as u32,
            date,
        );
        let (from, to) = (
            calendar["fromIndex"].as_i64().unwrap_or(i64::MAX),
            calendar["toIndex"].as_i64().unwrap_or(i64::MIN),
        );
        if index.is_some_and(|i| (i as i64) >= from && (i as i64) <= to) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) async fn date_was_settled(
    c: &mut PgConnection,
    schedule: Uuid,
    date: &str,
) -> Result<bool, StoreError> {
    let occurrence: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM recurring_issue_occurrences WHERE schedule_id=$1 AND due_date=$2",
    )
    .bind(schedule)
    .bind(date)
    .fetch_optional(&mut *c)
    .await?;
    Ok(occurrence.is_some() || date_was_skipped(c, schedule, date).await?)
}

fn stamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub(crate) async fn reserve(
    c: &mut PgConnection,
    schedule: &ScheduleRow,
    index: u64,
) -> Result<Occurrence, StoreError> {
    let payload = contract::recurring_payload(schedule.payload()?).map_err(invalid)?;
    let calendar = calendar(&payload)?;
    let due = recurrence::date(&calendar, index).map_err(invalid)?;
    let skipped = date_was_skipped(c, schedule.id, &due).await?;
    let revision =
        command_input_hash(&json!({"payload":payload,"updatedAt":stamp(schedule.updated_at)}));
    let inserted: Option<Occurrence> = sqlx::query_as(&format!("INSERT INTO recurring_issue_occurrences(workspace_id,schedule_id,due_date,scheduled_at,snapshot,state,reason,revision) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT DO NOTHING RETURNING {OCCURRENCE}"))
        .bind(&schedule.workspace_id)
        .bind(schedule.id)
        .bind(&due)
        .bind(recurrence::occurrence_at(&calendar, index).map_err(invalid)?)
        .bind(&payload)
        .bind(if skipped { "skipped" } else { "pending" })
        .bind(skipped.then_some("previously-skipped"))
        .bind(revision)
        .fetch_optional(&mut *c)
        .await?;
    if let Some(inserted) = inserted {
        return Ok(inserted);
    }
    Ok(sqlx::query_as(&format!(
        "SELECT {OCCURRENCE} FROM recurring_issue_occurrences WHERE schedule_id=$1 AND due_date=$2"
    ))
    .bind(schedule.id)
    .bind(&due)
    .fetch_one(&mut *c)
    .await?)
}

/// Records indexes `from..=to` as one calendar-scoped skipped range.
pub(crate) async fn record_skipped(
    c: &mut PgConnection,
    schedule: &ScheduleRow,
    reason: &str,
    from: i64,
    to: i64,
    payload: &Value,
) -> Result<i32, StoreError> {
    if to < from {
        return Ok(0);
    }
    let count = i32::try_from(to - from + 1).map_err(invalid)?;
    let calendar = calendar(payload)?;
    let date = |index: i64| {
        u64::try_from(index)
            .map_err(invalid)
            .and_then(|index| recurrence::date(&calendar, index).map_err(invalid))
    };
    sqlx::query("INSERT INTO recurring_issue_events(workspace_id,schedule_id,reason,calendar,count,from_date,to_date) VALUES($1,$2,$3,$4,$5,$6,$7)")
        .bind(&schedule.workspace_id)
        .bind(schedule.id)
        .bind(reason)
        .bind(json!({"firstDue":payload["firstDue"],"unit":payload["unit"],"interval":payload["interval"],"fromIndex":from,"toIndex":to}))
        .bind(count)
        .bind(date(from)?)
        .bind(date(to)?)
        .execute(&mut *c)
        .await?;
    Ok(count)
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Generated {
    issue_id: Uuid,
}

struct Generate<'a> {
    occurrence: &'a Occurrence,
    payload: Value,
}

#[async_trait]
impl CommandHandler for Generate<'_> {
    type Output = Generated;
    async fn authorize(
        &self,
        _: &mut PgConnection,
        _: &Actor,
        _: Option<&Generated>,
    ) -> Result<(), StoreError> {
        Ok(())
    }
    async fn run(
        &self,
        c: &mut PgConnection,
        actor: &Actor,
    ) -> Result<CommandResult<Generated>, StoreError> {
        let key = json!(self.occurrence.id);
        let options = IssueOptions::from_env();
        let mut events = vec![];
        let mut parent = None;
        let mut items = vec![&self.payload];
        items.extend(
            self.payload["subIssues"]
                .as_array()
                .ok_or(StoreError::InvalidInput)?,
        );
        for item in items {
            let properties = &item["properties"];
            let teams = properties["teamIds"]
                .as_array()
                .ok_or(StoreError::InvalidInput)?;
            let [team] = teams.as_slice() else {
                return Err(StoreError::TemplateApplication(
                    "Choose one team for each recurring issue.".into(),
                ));
            };
            let created = canonical_issue(
                c,
                actor,
                CanonicalIssue {
                    command_key: &key,
                    team: team
                        .as_str()
                        .and_then(|t| t.parse().ok())
                        .ok_or(StoreError::InvalidInput)?,
                    title: &item["title"],
                    content: item["content"].clone(),
                    properties,
                    parent,
                    project: None,
                    triage: false,
                    due_date: &self.occurrence.due_date,
                },
                options,
            )
            .await?;
            events.extend(created.events);
            parent.get_or_insert(created.value);
        }
        let issue_id = parent.ok_or(StoreError::InvalidInput)?;
        sqlx::query(
            "UPDATE recurring_issue_occurrences SET state='created',issue_id=$2 WHERE id=$1",
        )
        .bind(self.occurrence.id)
        .bind(issue_id)
        .execute(&mut *c)
        .await?;
        Ok(CommandResult {
            value: Generated { issue_id },
            resource_type: "issue".into(),
            resource_id: issue_id.to_string(),
            events,
        })
    }
}

/// Creates the occurrence's issue tree once, through a receipt keyed by the
/// occurrence. Runs on the caller's prepared transaction.
pub(crate) async fn generate(
    db: &Database,
    c: &mut PgConnection,
    actor: &Actor,
    occurrence: &Occurrence,
) -> Result<Option<Uuid>, StoreError> {
    if occurrence.state != "pending" {
        return Ok(occurrence.issue_id);
    }
    let snapshot = forge_core::json::parse(&occurrence.snapshot).map_err(invalid)?;
    let payload = contract::recurring_payload(snapshot).map_err(|_| {
        StoreError::TemplateApplication("The recurring issue template is invalid.".into())
    })?;
    let key = occurrence.id.to_string();
    let input = json!({"occurrenceId":occurrence.id,"revision":occurrence.revision});
    let result = commands::execute_in(
        db,
        c,
        actor,
        Command {
            key: &key,
            operation: "recurring.generate@1",
            input: &input,
            status: 201,
        },
        &Generate {
            occurrence,
            payload,
        },
    )
    .await?;
    Ok(Some(result.value.issue_id))
}
