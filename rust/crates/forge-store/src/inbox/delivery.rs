//! Each event is delivered in bounded recipient batches. Every batch re-reads
//! live membership, issue access and subscriptions in one budgeted transaction.
use crate::{
    Database, StoreError,
    jobs::{
        Code, Error,
        outbox::{self, Consumer, Event, Identity, Policy, Receipt, Reconciliation, Registry},
        runner::RunError,
    },
    resource_policy as policy,
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use forge_core::actor::{Actor, Authentication};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::{sync::Arc, time::Duration};
use tokio::time::Instant;
use uuid::Uuid;

pub const CONSUMER: &str = "shared-inbox-v1";
pub const RECIPIENT_BATCH: usize = 25;
pub const TOPICS: [&str; 12] = [
    "issue.created",
    "issue.updated",
    "issue.comment.created",
    "issue.comment.edited",
    "issue.comment.restored",
    "issue.comment.mentioned",
    "issue.reaction.changed",
    "issue.relationship-changed",
    "issue.file.attached",
    "issue.file.detached",
    "issue.restore",
    "issue.unarchive",
];
const PRIORITY: &str =
    "ARRAY['reaction','update','status','comment','reply','assignment','mention']";

fn failed<E>(_: E) -> RunError {
    RunError::Failed(Code::JobFailed.into())
}
fn permanent(code: Code) -> RunError {
    RunError::Failed(Error::permanent(code))
}

/// Strip unknown keys and validate the event payload like the source schema.
pub(crate) fn parse_payload(payload: &Value) -> Result<Value, ()> {
    let object = payload.as_object().ok_or(())?;
    let mut result = serde_json::Map::new();
    let issue = object.get("issueId").and_then(Value::as_str).ok_or(())?;
    if !forge_core::text::is_uuid(issue) {
        return Err(());
    }
    result.insert("issueId".into(), json!(issue));
    if let Some(comment) = object.get("commentId") {
        let comment = comment
            .as_str()
            .filter(|c| forge_core::text::is_uuid(c))
            .ok_or(())?;
        result.insert("commentId".into(), json!(comment));
    }
    if let Some(recipient) = object.get("recipientId") {
        let recipient = recipient.as_str().filter(|r| !r.is_empty()).ok_or(())?;
        result.insert("recipientId".into(), json!(recipient));
    }
    let history =
        forge_core::issues::history_details(object.get("history").cloned().ok_or(())?, true)
            .map_err(|_| ())?;
    result.insert("history".into(), history);
    Ok(Value::Object(result))
}

/// Serializes against pre-activation appends, then records the activation clock.
pub async fn activate(db: &Database) -> Result<Value, StoreError> {
    let mut tx = db.begin().await?;
    // Wait for pre-activation appends to commit; later appends get a later clock.
    sqlx::query("LOCK TABLE command_outbox_events IN SHARE MODE")
        .execute(&mut *tx)
        .await?;
    tx.prepare().await?;
    sqlx::query("INSERT INTO inbox_activation(consumer) VALUES($1) ON CONFLICT DO NOTHING")
        .bind(CONSUMER)
        .execute(&mut *tx)
        .await?;
    let at: Option<String> =
        sqlx::query_scalar("SELECT activated_at::text FROM inbox_activation WHERE consumer=$1")
            .bind(CONSUMER)
            .fetch_optional(&mut *tx)
            .await?;
    let at = at.ok_or(StoreError::Job(Code::JobFailed.into()))?;
    tx.commit().await?;
    Ok(json!({"activatedAt":at}))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reason {
    Assignments,
    Mentions,
    Comments,
    Status,
    IssueUpdates,
    Reactions,
}
struct Notification {
    reason: Reason,
    recipient: Option<String>,
    kind: &'static str,
}
fn notifications(topic: &str, payload: &Value) -> Result<Vec<Notification>, RunError> {
    let mut result = vec![];
    if topic == "issue.comment.mentioned" {
        let recipient = payload["recipientId"].as_str();
        if recipient.is_none() || payload["commentId"].is_null() {
            return Err(permanent(Code::InvalidInput));
        }
        result.push(Notification {
            reason: Reason::Mentions,
            recipient: recipient.map(str::to_owned),
            kind: "mention",
        });
    } else if topic.starts_with("issue.comment.") {
        if payload["commentId"].is_null() {
            return Err(permanent(Code::InvalidInput));
        }
        result.push(Notification {
            reason: Reason::Comments,
            recipient: None,
            kind: "comment",
        });
    } else {
        let changes = payload["history"]["changes"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for change in &changes {
            let to = change["to"].as_str().unwrap_or_default();
            if change["field"] == "assignee" && !to.is_empty() && change["to"] != change["from"] {
                result.push(Notification {
                    reason: Reason::Assignments,
                    recipient: Some(to.into()),
                    kind: "assignment",
                });
            }
        }
        if topic != "issue.created" {
            let status = changes.iter().any(|c| c["field"] == "status");
            let (reason, kind) = if topic == "issue.reaction.changed" {
                (Reason::Reactions, "reaction")
            } else if status {
                (Reason::Status, "status")
            } else {
                (Reason::IssueUpdates, "update")
            };
            result.push(Notification {
                reason,
                recipient: None,
                kind,
            });
        }
    }
    Ok(result)
}

/// Internal delivery policy: the live recipient must still be a member who can
/// read the unarchived issue; indirect reasons also require a subscription.
/// Channel settings control external alerts, not whether an inbox entry exists.
pub async fn eligible(
    c: &mut PgConnection,
    workspace: &str,
    issue: Uuid,
    actor_id: &str,
    direct_recipient: Option<&str>,
    user: &str,
) -> Result<bool, StoreError> {
    if user == actor_id || direct_recipient.is_some_and(|r| r != user) {
        return Ok(false);
    }
    let subject = Actor {
        user_id: user.into(),
        workspace_id: workspace.into(),
        workspace_role: String::new(),
        authentication: Authentication::Session {
            session_id: String::new(),
        },
        scopes: None,
        loop_scope: None,
    };
    let privileged: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM member WHERE organization_id=$1 AND user_id=$2 AND string_to_array(replace(role,' ',''),',') && ARRAY['owner','admin']::text[])")
        .bind(workspace)
        .bind(user)
        .fetch_one(&mut *c)
        .await?;
    let query = format!(
        "SELECT coalesce(i.properties->>'subscribers','') FROM issues i JOIN member m ON m.organization_id=$1 AND m.user_id=$3 WHERE i.id=$4 AND i.workspace_id=$1 AND i.archived_at IS NULL AND {}",
        policy::readable_issue(&subject, "i.id")
    );
    let subscribers: Option<String> = sqlx::query_scalar(&query)
        .bind(workspace)
        .bind(privileged)
        .bind(user)
        .bind(issue)
        .fetch_optional(&mut *c)
        .await?;
    Ok(subscribers.is_some_and(|s| {
        direct_recipient.is_some()
            || forge_core::issues::subscriber_ids(&s)
                .iter()
                .any(|id| id == user)
    }))
}

/// Remaining call budget for every statement, including lock waits.
async fn budget(c: &mut PgConnection, expires: Instant) -> Result<(), RunError> {
    let remaining = expires.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(failed(()));
    }
    sqlx::query("SELECT set_config('statement_timeout',$1,true)")
        .bind(remaining.as_millis().max(1).to_string())
        .execute(&mut *c)
        .await
        .map_err(failed)?;
    Ok(())
}
fn call_deadline(deadline: Option<DateTime<Utc>>, limit: Instant) -> Instant {
    let now = Instant::now();
    let mut result = (now + Duration::from_secs(30)).min(limit);
    if let Some(deadline) = deadline {
        let remaining = (deadline - Utc::now()).to_std().unwrap_or_default();
        result = result.min(now + remaining);
    }
    result
}
fn utf16_order(a: &String, b: &String) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// Deliver the next recipient batch. Returns whether the event is complete.
pub async fn deliver_event(
    db: &Database,
    event_id: Uuid,
    deadline: Option<DateTime<Utc>>,
    limit: Instant,
) -> Result<bool, RunError> {
    let expires = call_deadline(deadline, limit);
    tokio::time::timeout_at(expires, deliver_in(db, event_id, expires))
        .await
        .map_err(failed)?
}
async fn deliver_in(db: &Database, event_id: Uuid, expires: Instant) -> Result<bool, RunError> {
    let mut tx = db.begin().await.map_err(failed)?;
    budget(&mut tx, expires).await?;
    let source = sqlx::query(
        "SELECT e.workspace_id,e.topic,e.payload,a.actor_user_id FROM command_outbox_events e
         JOIN command_receipts r ON r.id=e.command_id AND r.workspace_id=e.workspace_id AND r.completed_at IS NOT NULL
         JOIN command_audit_events a ON a.command_id=e.command_id AND a.workspace_id=e.workspace_id
         JOIN inbox_activation activation ON activation.consumer=$2 AND e.created_at>=activation.activated_at
         WHERE e.id=$1",
    )
    .bind(event_id)
    .bind(CONSUMER)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?;
    let Some(source) = source else {
        tx.commit().await.map_err(failed)?;
        return Ok(true);
    };
    let workspace: String = source.try_get("workspace_id").map_err(failed)?;
    let topic: String = source.try_get("topic").map_err(failed)?;
    let actor_id: String = source.try_get("actor_user_id").map_err(failed)?;
    if !TOPICS.contains(&topic.as_str()) {
        return Err(permanent(Code::InvalidInput));
    }
    let payload =
        parse_payload(&source.try_get::<Value, _>("payload").map_err(failed)?).map_err(failed)?;
    if payload["history"]["actor"]["userId"] != actor_id.as_str() {
        return Err(permanent(Code::InvalidInput));
    }
    budget(&mut tx, expires).await?;
    sqlx::query("SELECT public.forge_lock_issue_graph($1)")
        .bind(&workspace)
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    budget(&mut tx, expires).await?;
    let retained: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM command_outbox_events WHERE id=$1 FOR KEY SHARE")
            .bind(event_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(failed)?;
    if retained.is_none() {
        tx.commit().await.map_err(failed)?;
        return Ok(true);
    }
    budget(&mut tx, expires).await?;
    let mut progress: Option<(Value, i32, bool)> = sqlx::query_as(
        "SELECT recipient_ids,next_recipient,complete FROM inbox_deliveries WHERE event_id=$1 FOR UPDATE",
    )
    .bind(event_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?;
    if progress.as_ref().is_some_and(|p| p.2) {
        tx.commit().await.map_err(failed)?;
        return Ok(true);
    }
    tx.prepare().await.map_err(failed)?;
    let finish = async |tx: &mut crate::database::JournalTransaction| -> Result<(), RunError> {
        budget(tx, expires).await?;
        sqlx::query("INSERT INTO inbox_deliveries(event_id,complete) VALUES($1,true) ON CONFLICT(event_id) DO UPDATE SET complete=true,delivered_at=clock_timestamp()")
            .bind(event_id)
            .execute(&mut **tx)
            .await
            .map_err(failed)?;
        Ok(())
    };
    if payload["history"]["origin"] == "import" {
        finish(&mut tx).await?;
        tx.commit().await.map_err(failed)?;
        return Ok(true);
    }
    let issue_id: Uuid = payload["issueId"]
        .as_str()
        .unwrap_or_default()
        .parse()
        .map_err(failed)?;
    budget(&mut tx, expires).await?;
    let issue: Option<(Uuid, Uuid, Value, bool)> = sqlx::query_as(
        "SELECT id,team_id,properties,(deleted_at IS NOT NULL OR archived_at IS NOT NULL OR purged_at IS NOT NULL) FROM issues WHERE id=$1 AND workspace_id=$2 FOR SHARE",
    )
    .bind(issue_id)
    .bind(&workspace)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?;
    let Some((issue_id, team, properties, inactive)) = issue.filter(|i| !i.3) else {
        finish(&mut tx).await?;
        tx.commit().await.map_err(failed)?;
        return Ok(true);
    };
    let _ = inactive;
    budget(&mut tx, expires).await?;
    sqlx::query("SELECT id FROM teams WHERE id=$1 FOR SHARE")
        .bind(team)
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    let comment = payload["commentId"].as_str().and_then(|id| {
        properties["comments"]
            .as_array()?
            .iter()
            .find(|c| c["id"] == id && !matches!(c.get("deleted"), Some(Value::Bool(true))))
    });
    if payload["commentId"].is_string() && comment.is_none() {
        finish(&mut tx).await?;
        tx.commit().await.map_err(failed)?;
        return Ok(true);
    }
    let reply = comment.is_some_and(|c| c["parentId"].as_str().is_some_and(|p| !p.is_empty()));
    let kinds = notifications(&topic, &payload)?;
    if progress.is_none() {
        let mut recipients =
            forge_core::issues::subscriber_ids(properties["subscribers"].as_str().unwrap_or(""));
        for notification in &kinds {
            if let Some(r) = &notification.recipient
                && !recipients.contains(r)
            {
                recipients.push(r.clone());
            }
        }
        recipients.sort_by(utf16_order);
        budget(&mut tx, expires).await?;
        sqlx::query(
            "INSERT INTO inbox_deliveries(event_id,complete,recipient_ids) VALUES($1,false,$2)",
        )
        .bind(event_id)
        .bind(json!(recipients))
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
        progress = Some((json!(recipients), 0, false));
    }
    let (recipients, next, _) = progress.ok_or_else(|| failed(()))?;
    let recipients: Vec<String> = serde_json::from_value(recipients).map_err(failed)?;
    let start = (next.max(0) as usize).min(recipients.len());
    let batch = &recipients[start..(start + RECIPIENT_BATCH).min(recipients.len())];
    for user in batch {
        budget(&mut tx, expires).await?;
        sqlx::query("SELECT id FROM member WHERE organization_id=$1 AND user_id=$2 FOR SHARE")
            .bind(&workspace)
            .bind(user)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        budget(&mut tx, expires).await?;
        sqlx::query("SELECT id FROM team_members WHERE workspace_id=$1 AND team_id=$2 AND user_id=$3 FOR SHARE")
            .bind(&workspace)
            .bind(team)
            .bind(user)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        for notification in &kinds {
            let kind = if notification.kind == "comment" && reply {
                "reply"
            } else {
                notification.kind
            };
            budget(&mut tx, expires).await?;
            let direct = matches!(notification.reason, Reason::Assignments | Reason::Mentions)
                .then(|| notification.recipient.as_deref().unwrap_or_default());
            if !eligible(&mut tx, &workspace, issue_id, &actor_id, direct, user)
                .await
                .map_err(failed)?
            {
                continue;
            }
            budget(&mut tx, expires).await?;
            // A subscribed comment and direct mention are one activity; the direct reason wins.
            sqlx::query(&format!("INSERT INTO inbox_activity(workspace_id,user_id,issue_id,command_id,event_id,kind,occurred_at)
                SELECT workspace_id,$2,$3,command_id,id,$4,created_at FROM command_outbox_events WHERE id=$1
                ON CONFLICT (workspace_id,user_id,issue_id,command_id) DO UPDATE
                SET event_id=EXCLUDED.event_id,kind=EXCLUDED.kind,occurred_at=EXCLUDED.occurred_at,
                  delivery_revision=nextval('inbox_activity_delivery_revision_seq')
                WHERE array_position({PRIORITY},EXCLUDED.kind) > array_position({PRIORITY},inbox_activity.kind)"))
                .bind(event_id)
                .bind(user)
                .bind(issue_id)
                .bind(kind)
                .execute(&mut *tx)
                .await
                .map_err(failed)?;
        }
    }
    let next = start + batch.len();
    let complete = next >= recipients.len();
    budget(&mut tx, expires).await?;
    sqlx::query("UPDATE inbox_deliveries SET next_recipient=$2,complete=$3,delivered_at=clock_timestamp() WHERE event_id=$1")
        .bind(event_id)
        .bind(next as i32)
        .bind(complete)
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    if Instant::now() >= expires {
        return Err(failed(()));
    }
    tx.commit().await.map_err(failed)?;
    Ok(complete)
}

struct InboxConsumer {
    db: Database,
    id: String,
    topic: &'static str,
    starts_at: DateTime<Utc>,
}
#[async_trait]
impl Consumer for InboxConsumer {
    fn id(&self) -> &str {
        &self.id
    }
    fn provider_id(&self) -> &str {
        CONSUMER
    }
    fn topic(&self) -> &str {
        self.topic
    }
    fn event_version(&self) -> i64 {
        1
    }
    fn starts_at(&self) -> DateTime<Utc> {
        self.starts_at
    }
    fn policy(&self) -> Policy {
        Policy::ProviderIdempotent {
            window_ms: 365 * 24 * 60 * 60 * 1000,
        }
    }
    fn parse(&self, payload: &Value) -> Result<Value, ()> {
        parse_payload(payload)
    }
    async fn reconcile(&self, identity: &Identity) -> Result<Reconciliation, RunError> {
        let expires = call_deadline(identity.deadline, identity.expires);
        let lookup = async {
            let mut tx = self.db.begin().await.map_err(failed)?;
            budget(&mut tx, expires).await?;
            let found: Vec<i32> = sqlx::query_scalar(
                "SELECT 1 FROM inbox_deliveries WHERE event_id=$1 AND complete
                 UNION ALL SELECT 1 WHERE NOT EXISTS (SELECT 1 FROM command_outbox_events WHERE id=$1)",
            )
            .bind(identity.event_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(failed)?;
            tx.commit().await.map_err(failed)?;
            Ok(if found.is_empty() {
                Reconciliation::Absent
            } else {
                Reconciliation::Accepted(Receipt {
                    reference: identity.event_id.to_string(),
                })
            })
        };
        tokio::time::timeout_at(expires, lookup)
            .await
            .map_err(failed)?
    }
    async fn deliver(&self, event: &Event, identity: &Identity) -> Result<Receipt, RunError> {
        if !deliver_event(&self.db, event.id, identity.deadline, identity.expires).await? {
            return Err(RunError::DeferredFor(0));
        }
        Ok(Receipt {
            reference: event.id.to_string(),
        })
    }
}

/// One consumer per topic, starting at the activation barrier; none before it.
pub async fn consumers(db: &Database) -> Result<Vec<Arc<dyn Consumer>>, StoreError> {
    let activated: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT activated_at FROM inbox_activation WHERE consumer=$1")
            .bind(CONSUMER)
            .fetch_optional(db.pool())
            .await?;
    let Some(starts_at) = activated else {
        return Ok(vec![]);
    };
    Ok(TOPICS
        .iter()
        .map(|topic| {
            Arc::new(InboxConsumer {
                db: db.clone(),
                id: format!("inbox-{}-v1", topic.replace('.', "-")),
                topic,
                starts_at,
            }) as Arc<dyn Consumer>
        })
        .collect())
}

/// Deliver due inbox events and record the `inbox.delivery` heartbeat.
pub async fn run(db: &Database, limit: i64) -> Result<Value, StoreError> {
    let result = async {
        let consumers = consumers(db).await?;
        if consumers.is_empty() {
            return Ok(json!({"scheduled":0,"outcomes":[],"inactive":true}));
        }
        let registry = Registry::new(consumers)?;
        Ok::<_, StoreError>(outbox::run(db, &registry, limit).await?)
    }
    .await;
    match result {
        Ok(value) => {
            if value["inactive"] != true {
                let healthy = value["outcomes"].as_array().is_some_and(|o| {
                    o.iter()
                        .all(|o| o["state"] == "completed" || o["state"] == "deferred")
                });
                crate::operational_health::heartbeat(db, "inbox.delivery", healthy).await?;
            }
            Ok(value)
        }
        Err(error) => {
            crate::operational_health::heartbeat(db, "inbox.delivery", false).await?;
            Err(error)
        }
    }
}
