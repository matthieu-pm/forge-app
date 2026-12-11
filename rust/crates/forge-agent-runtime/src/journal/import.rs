//! Operator import of conversations that previously ran on EVE. The application
//! materializes history from its own ledger; this module stores it as one
//! completed, unmanaged conversation head that a later native run can continue.
use super::*;
use crate::engine::ImportBinding;

const CONFLICT: Error = Error("The runtime conversation already has different history.");

/// Trusted history for one application thread. `fingerprint` identifies the
/// exact application input (ledger digest and binding), not the snapshot.
pub struct ImportedConversation {
    pub conversation: Uuid,
    pub run: Uuid,
    pub workspace: String,
    pub user: String,
    pub provider: String,
    pub model: String,
    pub history: Vec<Value>,
    pub usage: (u64, u64),
    pub fingerprint: String,
    pub completed_at: DateTime<Utc>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportOutcome {
    Created,
    Replaced,
    Unchanged,
}
/// Read-only view of an imported conversation for parity verification.
pub struct ImportedHead {
    pub last_run_id: Option<Uuid>,
    pub execution_run_id: Option<Uuid>,
    pub generation: u64,
    pub managed: bool,
    pub runs: u64,
    pub fingerprint: Option<String>,
    pub state: Option<State>,
}
fn hash(fingerprint: &str) -> String {
    format!(
        "{:x}",
        Sha256::digest(format!("forge-eve-import:{fingerprint}").as_bytes())
    )
}
async fn lock_import(connection: &mut PgConnection, conversation: Uuid) -> Result<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,2026121101))")
        .bind(conversation.to_string())
        .execute(connection)
        .await
        .map_err(|_| FAILED)?;
    Ok(())
}

/// Owner workspace, owner user, last run, execution run, generation, managed.
type HeadRow = (String, String, Option<Uuid>, Option<Uuid>, i64, bool);

impl Store {
    /// Idempotent per conversation: the same fingerprint returns `Unchanged`.
    /// `replaceable` lists fingerprints of this thread's earlier attempts. An
    /// existing conversation is replaced only when its root was written by one
    /// of them (an interrupted or rolled-back import the application no longer
    /// references); any other history is never overwritten.
    pub async fn import_conversation(
        &self,
        input: &ImportedConversation,
        replaceable: &[String],
    ) -> Result<ImportOutcome> {
        if input.fingerprint.is_empty() || input.fingerprint.len() > 256 {
            return Err(INVALID);
        }
        let state = State::imported(
            ImportBinding {
                user: &input.user,
                workspace: &input.workspace,
                run: &input.run.to_string(),
                provider: &input.provider,
                model: &input.model,
            },
            input.history.clone(),
            input.usage,
        )?;
        let text = javascript_stringify(&state.snapshot());
        if text.len() > LIMIT {
            return Err(INVALID);
        }
        let deadline = DateTime::from_timestamp_millis(input.completed_at.timestamp_millis())
            .ok_or(INVALID)?;
        let initial = hash(&input.fingerprint);
        let mut tx = self.pool.begin().await.map_err(|_| FAILED)?;
        lock_import(&mut tx, input.conversation).await?;
        let existing: Option<(String, String, Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
            "SELECT workspace_id,user_id,last_run_id,execution_run_id FROM forge_runtime.conversations WHERE id=$1 FOR UPDATE",
        )
        .bind(input.conversation)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| FAILED)?;
        let mut outcome = ImportOutcome::Created;
        if let Some((workspace, user, last, execution)) = existing {
            if workspace != input.workspace || user != input.user {
                return Err(INVALID);
            }
            let sessions: Vec<(Uuid, String)> = sqlx::query_as(
                "SELECT run_id,initial_hash FROM forge_runtime.sessions WHERE conversation_id=$1",
            )
            .bind(input.conversation)
            .fetch_all(&mut *tx)
            .await
            .map_err(|_| FAILED)?;
            if last == Some(input.run)
                && execution == Some(input.run)
                && sessions == [(input.run, initial.clone())]
            {
                tx.commit().await.map_err(|_| FAILED)?;
                return Ok(ImportOutcome::Unchanged);
            }
            let hashes: Vec<String> = replaceable.iter().map(|f| hash(f)).collect();
            let ours: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM forge_runtime.sessions WHERE conversation_id=$1 AND parent_run_id IS NULL AND initial_hash=ANY($2))",
            )
            .bind(input.conversation)
            .bind(&hashes)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| FAILED)?;
            if !ours {
                return Err(CONFLICT);
            }
            sqlx::query("DELETE FROM forge_runtime.conversations WHERE id=$1")
                .bind(input.conversation)
                .execute(&mut *tx)
                .await
                .map_err(|_| FAILED)?;
            outcome = ImportOutcome::Replaced;
        }
        // A run ID belongs to one conversation for its whole life.
        let foreign: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM forge_runtime.sessions WHERE run_id=$1)",
        )
        .bind(input.run)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| FAILED)?;
        if foreign {
            return Err(CONFLICT);
        }
        sqlx::query(
            "INSERT INTO forge_runtime.conversations(id,workspace_id,user_id) VALUES($1,$2,$3)",
        )
        .bind(input.conversation)
        .bind(&input.workspace)
        .bind(&input.user)
        .execute(&mut *tx)
        .await
        .map_err(|_| FAILED)?;
        sqlx::query("INSERT INTO forge_runtime.sessions(run_id,workspace_id,user_id,initial_hash,engine_state,deadline,conversation_id) VALUES($1,$2,$3,$4,$5::jsonb,$6,$7)")
            .bind(input.run).bind(&input.workspace).bind(&input.user).bind(&initial).bind(text).bind(deadline).bind(input.conversation)
            .execute(&mut *tx).await.map_err(|_| FAILED)?;
        sqlx::query("UPDATE forge_runtime.conversations SET last_run_id=$2,execution_run_id=$2,current_delivery_run_id=$2,generation=1,managed=false,updated_at=clock_timestamp() WHERE id=$1")
            .bind(input.conversation)
            .bind(input.run)
            .execute(&mut *tx)
            .await
            .map_err(|_| FAILED)?;
        tx.commit().await.map_err(|_| FAILED)?;
        Ok(outcome)
    }

    /// Reads an imported head without a run channel. The state is restored
    /// only when the named run is still bound to the expected owner.
    pub async fn imported_head(
        &self,
        conversation: Uuid,
        run: Uuid,
        workspace: &str,
        user: &str,
    ) -> Result<Option<ImportedHead>> {
        let head: Option<HeadRow> = sqlx::query_as(
            "SELECT workspace_id,user_id,last_run_id,execution_run_id,generation,managed FROM forge_runtime.conversations WHERE id=$1",
        )
        .bind(conversation)
        .fetch_optional(&self.pool)
        .await
        .map_err(|_| FAILED)?;
        let Some((owner_workspace, owner_user, last, execution, generation, managed)) = head else {
            return Ok(None);
        };
        if owner_workspace != workspace || owner_user != user {
            return Err(INVALID);
        }
        let runs: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM forge_runtime.sessions WHERE conversation_id=$1",
        )
        .bind(conversation)
        .fetch_one(&self.pool)
        .await
        .map_err(|_| FAILED)?;
        let session: Option<(String, String)> = sqlx::query_as(
            "SELECT initial_hash,engine_state::text FROM forge_runtime.sessions WHERE run_id=$1 AND conversation_id=$2 AND workspace_id=$3 AND user_id=$4 AND parent_run_id IS NULL",
        )
        .bind(run)
        .bind(conversation)
        .bind(workspace)
        .bind(user)
        .fetch_optional(&self.pool)
        .await
        .map_err(|_| FAILED)?;
        let (fingerprint, state) = match session {
            Some((initial, snapshot)) => {
                let value = forge_core::json::parse(&snapshot).map_err(|_| FAILED)?;
                (
                    Some(initial),
                    State::restore_imported(value, workspace, user, &run.to_string()).ok(),
                )
            }
            None => (None, None),
        };
        Ok(Some(ImportedHead {
            last_run_id: last,
            execution_run_id: execution,
            generation: generation as u64,
            managed,
            runs: runs as u64,
            fingerprint,
            state,
        }))
    }

    /// Whether `fingerprint` is the one stored for an imported head.
    pub fn import_fingerprint_matches(stored: &str, fingerprint: &str) -> bool {
        stored == hash(fingerprint)
    }

    /// Removes an import that no native run has continued. Returns false and
    /// keeps the history when the conversation has advanced past the import.
    pub async fn discard_import(
        &self,
        conversation: Uuid,
        run: Uuid,
        workspace: &str,
        user: &str,
    ) -> Result<bool> {
        let mut tx = self.pool.begin().await.map_err(|_| FAILED)?;
        lock_import(&mut tx, conversation).await?;
        let head: Option<(String, String)> = sqlx::query_as(
            "SELECT workspace_id,user_id FROM forge_runtime.conversations WHERE id=$1 FOR UPDATE",
        )
        .bind(conversation)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| FAILED)?;
        let Some((owner_workspace, owner_user)) = head else {
            return Ok(true);
        };
        if owner_workspace != workspace || owner_user != user {
            return Err(INVALID);
        }
        let runs: Vec<Uuid> = sqlx::query_scalar(
            "SELECT run_id FROM forge_runtime.sessions WHERE conversation_id=$1",
        )
        .bind(conversation)
        .fetch_all(&mut *tx)
        .await
        .map_err(|_| FAILED)?;
        if runs != [run] {
            return Ok(false);
        }
        sqlx::query("DELETE FROM forge_runtime.conversations WHERE id=$1")
            .bind(conversation)
            .execute(&mut *tx)
            .await
            .map_err(|_| FAILED)?;
        tx.commit().await.map_err(|_| FAILED)?;
        Ok(true)
    }
}
