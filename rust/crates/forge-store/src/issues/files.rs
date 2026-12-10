//! Attaching and detaching verified uploads on an issue or one of its comments.
use super::*;
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Filed {
    issue_id: Uuid,
}
struct Files<'a> {
    input: &'a Value,
    issue: Uuid,
    team: Uuid,
    comment: Option<Uuid>,
    ids: Vec<Uuid>,
}
fn reject(message: &'static str) -> StoreError {
    StoreError::IssueRejected(message)
}
impl Files<'_> {
    /// The current issue, readable, unarchived and in the commanded team.
    async fn issue(
        &self,
        connection: &mut PgConnection,
        actor: &Actor,
        lock: bool,
    ) -> Result<Value, StoreError> {
        let identity = policy::issue(connection, actor, self.issue, lock).await?;
        if identity.team_id != self.team {
            return Err(StoreError::Forbidden);
        }
        let properties: Value = sqlx::query_scalar(
            "SELECT properties FROM issues WHERE id=$1 AND workspace_id=$2 AND team_id=$3 AND archived_at IS NULL",
        )
        .bind(self.issue)
        .bind(&actor.workspace_id)
        .bind(self.team)
        .fetch_optional(&mut *connection)
        .await?
        .ok_or(StoreError::Forbidden)?;
        if let Some(comment) = self.comment {
            let allowed = properties["comments"].as_array().is_some_and(|comments| {
                comments.iter().any(|c| {
                    text(c, "id") == comment.to_string()
                        && c["deleted"] != true
                        && (text(c, "author") == actor.user_id || policy::privileged(actor))
                })
            });
            if !allowed {
                return Err(StoreError::Forbidden);
            }
        }
        Ok(properties)
    }
    async fn creation_job(
        &self,
        connection: &mut PgConnection,
        actor: &Actor,
    ) -> Result<(), StoreError> {
        let key = self.input.get("creationKey").and_then(Value::as_str);
        let index = self.input.get("creationIndex").and_then(Value::as_i64);
        if key.is_none() && index.is_none() {
            return Ok(());
        }
        let (Some(key), Some(index)) = (key, index) else {
            return Err(reject("Invalid creation recovery command."));
        };
        if text(self.input, "action") != "attach" || self.comment.is_some() {
            return Err(reject("Invalid creation recovery command."));
        }
        let encoded: Option<Option<String>> = sqlx::query_scalar(
            "SELECT encoded_value FROM product_state WHERE workspace_id=$1 AND owner_id=$2 AND key=$3 FOR UPDATE",
        )
        .bind(&actor.workspace_id)
        .bind(format!("user:{}", actor.user_id))
        .bind(contract::creation_file_job_key(&self.issue.to_string()))
        .fetch_optional(&mut *connection)
        .await?;
        // The saved value is a JSON string whose content is the job's JSON.
        let job = encoded
            .flatten()
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .and_then(|inner| serde_json::from_str::<Value>(inner.as_str()?).ok())
            .and_then(contract::creation_file_job);
        let valid = job.is_some_and(|job| {
            job["completed"] != true
                && job["creationKey"] == key
                && job["teamId"] == self.team.to_string()
                && job["next"].as_i64() == Some(index)
                && job["files"]
                    .as_array()
                    .is_some_and(|files| (index as usize) < files.len())
        });
        if !valid {
            return Err(reject(
                "The pending file job changed or was discarded. Reload the issue.",
            ));
        }
        Ok(())
    }
}
#[async_trait]
impl CommandHandler for Files<'_> {
    type Output = Filed;
    async fn authorize(
        &self,
        connection: &mut PgConnection,
        actor: &Actor,
        _value: Option<&Filed>,
    ) -> Result<(), StoreError> {
        mutation_fence(connection, actor).await?;
        fields::require_team(connection, actor, self.team).await?;
        self.issue(connection, actor, false).await.map(|_| ())
    }
    async fn run(
        &self,
        connection: &mut PgConnection,
        actor: &Actor,
    ) -> Result<CommandResult<Filed>, StoreError> {
        sqlx::query("SELECT public.forge_lock_issue_graph($1)")
            .bind(&actor.workspace_id)
            .execute(&mut *connection)
            .await?;
        let mut properties = self.issue(connection, actor, true).await?;
        let position = self.comment.map(|comment| {
            properties["comments"]
                .as_array()
                .and_then(|comments| {
                    comments
                        .iter()
                        .position(|c| text(c, "id") == comment.to_string())
                })
                .expect("authorized comment")
        });
        if let Some(position) = position {
            let comment = &properties["comments"][position];
            if comment.get("version").and_then(Value::as_i64).unwrap_or(0)
                != self.input["expectedVersion"].as_i64().unwrap_or(0)
            {
                return Err(reject(
                    "This comment changed. Reload before changing its files.",
                ));
            }
        }
        self.creation_job(connection, actor).await?;
        let current = match position {
            Some(position) => &properties["comments"][position]["attachments"],
            None => &properties["attachments"],
        };
        let current = if current.is_null() {
            json!([])
        } else {
            current.clone()
        };
        let attachments = if text(self.input, "action") == "attach" {
            comments::bind_files(
                connection,
                actor,
                self.issue,
                &self.ids,
                current,
                self.comment,
            )
            .await?
        } else {
            let current = current
                .as_array()
                .cloned()
                .ok_or(StoreError::InvalidInput)?;
            let targets: Vec<String> = self.ids.iter().map(Uuid::to_string).collect();
            if targets
                .iter()
                .any(|id| !current.iter().any(|f| text(f, "fileId") == id))
            {
                return Err(reject("This file is no longer attached. Reload the issue."));
            }
            let detached = sqlx::query(
                "UPDATE resource_files SET attachment_state='detached' WHERE workspace_id=$1 AND issue_id=$2 AND id=ANY($3) AND attachment_state='attached' AND comment_id IS NOT DISTINCT FROM $4",
            )
            .bind(&actor.workspace_id)
            .bind(self.issue)
            .bind(&self.ids)
            .bind(self.comment)
            .execute(&mut *connection)
            .await?
            .rows_affected();
            if detached != self.ids.len() as u64 {
                return Err(reject("The attachment is unavailable. Reload the issue."));
            }
            json!(
                current
                    .into_iter()
                    .filter(|f| !targets.iter().any(|id| text(f, "fileId") == id))
                    .collect::<Vec<_>>()
            )
        };
        match position {
            Some(position) => {
                let comment = &mut properties["comments"][position];
                let version = comment.get("version").and_then(Value::as_i64).unwrap_or(0);
                comment["attachments"] = attachments;
                comment["version"] = json!(version + 1);
            }
            None => properties["attachments"] = attachments,
        }
        sqlx::query("UPDATE issues SET properties=$1 WHERE id=$2")
            .bind(properties)
            .bind(self.issue)
            .execute(connection)
            .await?;
        let topic = if text(self.input, "action") == "attach" {
            "issue.file.attached"
        } else {
            "issue.file.detached"
        };
        let payload =
            json!({"issueId":self.issue,"fileIds":self.input["fileIds"],"commentId":self.comment});
        Ok(CommandResult {
            value: Filed {
                issue_id: self.issue,
            },
            resource_type: "issue".into(),
            resource_id: self.issue.to_string(),
            events: vec![OutboxEvent {
                topic: topic.into(),
                payload: payload.as_object().unwrap().clone(),
            }],
        })
    }
}
/// Applies one browser file command. Rejections are returned as results, not
/// errors, so the browser keeps its pending upload state.
pub async fn files(database: &Database, actor: &Actor, input: Value) -> Result<Value, StoreError> {
    let input = contract::files(input).map_err(|_| StoreError::InvalidInput)?;
    let issue = id(&input, "issueId")?;
    let ids = input["fileIds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| Uuid::parse_str(id.as_str().unwrap_or("")))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StoreError::InvalidInput)?;
    let comment = input
        .get("commentId")
        .map(|_| id(&input, "commentId"))
        .transpose()?;
    match commands::execute(
        database,
        actor,
        Command {
            key: text(&input, "commandKey"),
            operation: "issues.files@1",
            input: &input,
            status: 200,
        },
        &Files {
            input: &input,
            issue,
            team: id(&input, "teamId")?,
            comment,
            ids,
        },
    )
    .await
    {
        Ok(result) => Ok(
            json!({"status":"saved","records":read_current(database,actor,&[issue]).await?,"replayed":result.replayed}),
        ),
        Err(StoreError::IssueRejected(message)) => {
            Ok(json!({"status":"rejected","message":message,"records":[]}))
        }
        Err(error) => Err(error),
    }
}
/// The current readable, unarchived issue row; empty when it is not visible.
pub async fn detail(database: &Database, actor: &Actor, issue: Uuid) -> Result<Value, StoreError> {
    policy::scope(actor, ApiScope::IssuesRead)?;
    Ok(json!(read_current(database, actor, &[issue]).await?))
}
