//! A recipient's inbox page. Every read re-authorizes the issue and comment;
//! cursors are bound to the caller's session and workspace.
use crate::{
    Database, StoreError, authority::current_actor, issues, resource_policy as policy,
    workspaces::lock_workspace,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use forge_core::{
    actor::{Actor, ApiScope, Authentication},
    definitions::DefinitionValue,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::FromRow;
use std::collections::BTreeSet;
use uuid::Uuid;

const PAGE: usize = 100;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Cursor {
    binding: String,
    time: String,
    issue_id: Uuid,
    command_id: Uuid,
}
#[derive(FromRow)]
struct Activity {
    issue_id: Uuid,
    command_id: Uuid,
    kind: String,
    payload: Value,
    actor_user_id: String,
    actor_name: String,
    delivery_revision: String,
    occurred_at: String,
}
fn message(kind: &str) -> &'static str {
    match kind {
        "assignment" => "Assigned this issue to you.",
        "mention" => "Mentioned you in a comment.",
        "comment" => "Updated the discussion.",
        "reply" => "Replied to the discussion.",
        "status" => "Changed the issue status.",
        "update" => "Updated this issue.",
        _ => "Reacted to the discussion.",
    }
}
fn rejected(message: &'static str) -> StoreError {
    StoreError::IssueRejected(message)
}

/// `enabled` mirrors `FORGE_INBOX_DELIVERY_ENABLED`; disabled inboxes are empty.
pub async fn query(
    db: &Database,
    actor: &Actor,
    cursor: Option<&str>,
    enabled: bool,
) -> Result<Value, StoreError> {
    let mut tx = db.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
        .execute(&mut *tx)
        .await?;
    lock_workspace(&mut tx, &actor.workspace_id, false).await?;
    let current = current_actor(&mut tx, actor).await?;
    policy::scope(&current, ApiScope::IssuesRead)?;
    let session = match &current.authentication {
        Authentication::Session { session_id } => session_id.clone(),
        _ => String::new(),
    };
    if !enabled {
        tx.commit().await?;
        return Ok(
            json!({"workspaceId":current.workspace_id,"userId":current.user_id,"sessionId":session,"entries":[],"nextCursor":null}),
        );
    }
    let binding = format!(
        "{:x}",
        Sha256::digest(
            json!([
                current.workspace_id,
                current.user_id,
                current.authentication
            ])
            .to_string()
            .as_bytes()
        )
    );
    let before = match cursor.filter(|c| !c.is_empty()) {
        Some(encoded) => {
            let bytes = URL_SAFE_NO_PAD
                .decode(encoded.trim_end_matches('='))
                .map_err(|_| StoreError::InvalidInput)?;
            let cursor: Cursor =
                serde_json::from_slice(&bytes).map_err(|_| StoreError::InvalidInput)?;
            if !forge_core::text::is_datetime(&cursor.time) {
                return Err(StoreError::InvalidInput);
            }
            if cursor.binding != binding {
                return Err(rejected("The inbox cursor belongs to another session."));
            }
            Some(cursor)
        }
        None => None,
    };
    let sql = format!(
        r#"WITH authorized AS (
        SELECT n.issue_id,n.command_id,n.kind,e.payload,a.actor_user_id,coalesce(u.name,'Former member') actor_name,
          max(n.delivery_revision) OVER (PARTITION BY n.issue_id)::text AS delivery_revision,
          to_char(n.occurred_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"') occurred_at
        FROM inbox_activity n
        JOIN command_outbox_events e ON e.id=n.event_id AND e.workspace_id=n.workspace_id
        JOIN command_audit_events a ON a.command_id=n.command_id AND a.workspace_id=n.workspace_id
        LEFT JOIN "user" u ON u.id=a.actor_user_id
        WHERE n.workspace_id=$1 AND n.user_id=$3
          AND {}
          AND (e.payload->>'commentId' IS NULL OR EXISTS (
            SELECT 1 FROM issues i,jsonb_array_elements(coalesce(i.properties->'comments','[]'::jsonb)) c
            WHERE i.id=n.issue_id AND c->>'id'=e.payload->>'commentId' AND coalesce(c->>'deleted','false')<>'true'
          ))
        ) SELECT * FROM authorized
        WHERE $4::text IS NULL OR (occurred_at::timestamptz,issue_id,command_id)<($4::timestamptz,$5::uuid,$6::uuid)
        ORDER BY occurred_at DESC,issue_id DESC,command_id DESC LIMIT 101"#,
        policy::readable_issue(&current, "n.issue_id")
    );
    let rows: Vec<Activity> = sqlx::query_as(&sql)
        .bind(&current.workspace_id)
        .bind(policy::privileged(&current))
        .bind(&current.user_id)
        .bind(before.as_ref().map(|c| c.time.clone()))
        .bind(before.as_ref().map(|c| c.issue_id))
        .bind(before.as_ref().map(|c| c.command_id))
        .fetch_all(&mut *tx)
        .await?;
    let page = &rows[..rows.len().min(PAGE)];
    let ids: Vec<Uuid> = page
        .iter()
        .map(|r| r.issue_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let records = if ids.is_empty() {
        vec![]
    } else {
        issues::read_rows(
            &mut tx,
            &current,
            Some(&ids),
            db.sla_gate(&current.workspace_id).0,
        )
        .await?
    };
    let teams: Vec<Uuid> = records
        .iter()
        .map(|r| r.team_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let field = |key: &str| -> Vec<String> {
        records
            .iter()
            .filter_map(|r| r.issue[key].as_str().filter(|s| !s.is_empty()))
            .map(str::to_owned)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    };
    let assignees = field("assignee");
    let projects: Vec<Uuid> = field("project")
        .iter()
        .filter_map(|id| id.parse().ok())
        .collect();
    let definitions: Vec<(Uuid, Value)> = sqlx::query_as(
        "SELECT team_id,value FROM issue_definition_scopes WHERE workspace_id=$1 AND team_id=ANY($2::uuid[])",
    )
    .bind(&current.workspace_id)
    .bind(&teams)
    .fetch_all(&mut *tx)
    .await?;
    let identifiers: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id,identifier FROM teams WHERE workspace_id=$1 AND id=ANY($2::uuid[])",
    )
    .bind(&current.workspace_id)
    .bind(&teams)
    .fetch_all(&mut *tx)
    .await?;
    let people: Vec<(String, String)> = sqlx::query_as(
        "SELECT u.id,u.name FROM \"user\" u JOIN member m ON m.user_id=u.id WHERE m.organization_id=$1 AND u.id=ANY($2::text[])",
    )
    .bind(&current.workspace_id)
    .bind(&assignees)
    .fetch_all(&mut *tx)
    .await?;
    let project_names: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id,name FROM projects WHERE workspace_id=$1 AND id=ANY($2::uuid[])")
            .bind(&current.workspace_id)
            .bind(&projects)
            .fetch_all(&mut *tx)
            .await?;
    let defaults = DefinitionValue::defaults().into_value();
    let mut entries: Vec<Value> = vec![];
    for row in page {
        let Some(record) = records
            .iter()
            .find(|r| r.issue["id"] == row.issue_id.to_string())
        else {
            continue;
        };
        let issue = &record.issue;
        let position = match entries.iter().position(|e| e["issue"]["id"] == issue["id"]) {
            Some(position) => position,
            None => {
                let workflow = definitions
                    .iter()
                    .find(|(team, _)| *team == record.team_id)
                    .map_or(&defaults, |(_, v)| v);
                let status = workflow["statuses"]["statuses"]
                    .as_array()
                    .and_then(|s| s.iter().find(|s| s["id"] == issue["status"]));
                let identifier = identifiers
                    .iter()
                    .find(|(id, _)| *id == record.team_id)
                    .map_or("ISSUE", |(_, i)| i.as_str());
                let mut summary = json!({
                    "id":issue["id"],
                    "identifier":format!("{identifier}-{}",issue["number"]),
                    "title":issue["title"],
                    "revision":issue.get("revision").filter(|r|!r.is_null()).cloned().unwrap_or(json!(0)),
                    "description":issue["description"],
                    "status":status.and_then(|s|s.get("name")).cloned().unwrap_or_else(||issue["status"].clone()),
                    "priority":issue["priority"],
                    "assignee":people.iter().find(|(id,_)|issue["assignee"]==id.as_str()).map(|(_,n)|n.as_str()),
                    "project":project_names.iter().find(|(id,_)|issue["project"]==id.to_string()).map(|(_,n)|n.as_str()),
                });
                if let Some(group) = status.and_then(|s| s.get("group")) {
                    summary["statusType"] = group.clone();
                }
                entries.push(json!({"id":format!("issue:{}",row.issue_id),"deliveryRevision":row.delivery_revision,"issue":summary,"events":[]}));
                entries.len() - 1
            }
        };
        let comment = issue["comments"].as_array().and_then(|comments| {
            comments.iter().find(|c| {
                row.payload["commentId"].is_string()
                    && c["id"] == row.payload["commentId"]
                    && c["deleted"] != true
            })
        });
        let event = json!({
            "id":format!("{}:{}",row.command_id,row.issue_id),
            "kind":row.kind,
            "actor":row.actor_name,
            "actorId":row.actor_user_id,
            "createdAt":row.occurred_at,
            "message":comment.and_then(|c|c.get("body")).filter(|b|!b.is_null()).cloned().unwrap_or_else(||json!(message(&row.kind))),
        });
        if let Some(events) = entries[position]["events"].as_array_mut() {
            events.insert(0, event);
        }
    }
    let next = match page.last() {
        Some(last) if rows.len() > PAGE => Some(
            URL_SAFE_NO_PAD.encode(
                serde_json::to_vec(&Cursor {
                    binding,
                    time: last.occurred_at.clone(),
                    issue_id: last.issue_id,
                    command_id: last.command_id,
                })
                .map_err(|_| StoreError::InvalidInput)?,
            ),
        ),
        _ => None,
    };
    tx.commit().await?;
    Ok(
        json!({"workspaceId":current.workspace_id,"userId":current.user_id,"sessionId":session,"entries":entries,"nextCursor":next}),
    )
}
