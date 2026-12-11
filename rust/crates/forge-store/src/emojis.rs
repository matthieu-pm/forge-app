//! Workspace custom emojis: members add PNG emojis; authors or admins remove them.
use crate::{Database, StoreError};
use forge_core::actor::{Actor, Authentication};
use serde_json::{Value, json};
use uuid::Uuid;

fn require_member(actor: &Actor) -> Result<(), StoreError> {
    if !matches!(actor.authentication, Authentication::Session { .. })
        || !actor.has_role(&["owner", "admin", "member"])
    {
        return Err(StoreError::Forbidden);
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct EmojiRow {
    id: Uuid,
    name: String,
    image: String,
    created_at: String,
    created_by: Option<String>,
    source_name: Option<String>,
    source_image: Option<String>,
}

pub async fn list(database: &Database, actor: &Actor) -> Result<Value, StoreError> {
    require_member(actor)?;
    let rows: Vec<EmojiRow> =
        sqlx::query_as(
            r#"SELECT e.id,e.name,e.image,to_char(e.created_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS created_at,e.created_by,u.name AS source_name,u.image AS source_image
               FROM workspace_emojis e LEFT JOIN "user" u ON u.id=e.created_by
               WHERE e.workspace_id=$1 AND e.deleted_at IS NULL ORDER BY e.name"#,
        )
        .bind(&actor.workspace_id)
        .fetch_all(database.pool())
        .await?;
    let privileged = actor.has_role(&["owner", "admin"]);
    Ok(json!(
        rows.into_iter()
            .map(|row| {
                let id = row.id.to_string();
                json!({
                    "id": id,
                    "name": row.name,
                    "image": row.image,
                    "createdAt": row.created_at,
                    "sourceName": row.source_name.filter(|name| !name.is_empty()).unwrap_or_else(|| "Workspace member".into()),
                    "sourceImage": row.source_image,
                    "value": forge_core::emojis::value(&id),
                    "canRemove": privileged || row.created_by.as_deref() == Some(actor.user_id.as_str()),
                })
            })
            .collect::<Vec<_>>()
    ))
}

pub async fn add(database: &Database, actor: &Actor, input: Value) -> Result<Value, StoreError> {
    require_member(actor)?;
    let (name, image) = forge_core::emojis::input(input).map_err(|_| StoreError::InvalidInput)?;
    let inserted = sqlx::query(
        "INSERT INTO workspace_emojis(workspace_id,created_by,name,image) VALUES($1,$2,$3,$4) ON CONFLICT DO NOTHING",
    )
    .bind(&actor.workspace_id)
    .bind(&actor.user_id)
    .bind(name)
    .bind(image)
    .execute(database.pool())
    .await?
    .rows_affected();
    if inserted == 0 {
        return Err(StoreError::Planning(
            "An emoji with this name already exists.",
        ));
    }
    list(database, actor).await
}

pub async fn remove(database: &Database, actor: &Actor, input: Value) -> Result<Value, StoreError> {
    require_member(actor)?;
    let id = forge_core::emojis::removal(input).map_err(|_| StoreError::InvalidInput)?;
    let removed = sqlx::query(
        "UPDATE workspace_emojis SET deleted_at=now() WHERE id=$1::uuid AND workspace_id=$2 AND deleted_at IS NULL AND ($3 OR created_by=$4)",
    )
    .bind(id)
    .bind(&actor.workspace_id)
    .bind(actor.has_role(&["owner", "admin"]))
    .bind(&actor.user_id)
    .execute(database.pool())
    .await?
    .rows_affected();
    if removed == 0 {
        return Err(StoreError::Planning(
            "This emoji could not be removed. It may already be removed, or you may not have permission.",
        ));
    }
    list(database, actor).await
}
