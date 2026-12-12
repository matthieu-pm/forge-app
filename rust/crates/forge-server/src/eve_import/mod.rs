//! Operator import of EVE-backed threads into the native runtime (milestone 5b).
//!
//! EVE keeps its session state in its own workflow storage, which Rust cannot
//! read. The import therefore rebuilds each conversation from the application's
//! event ledger, stores it as one completed runtime run named after the thread's
//! last application run, and then swaps the thread's EVE cursor for a native one.
//!
//! Per thread: a `prepared` receipt records the original EVE cursor, the runtime
//! write is idempotent, and the cursor swap commits together with the `imported`
//! receipt only if the thread did not change meanwhile. Rollback restores the
//! EVE cursor from the receipt. Threads with running work or open approvals or
//! questions are refused and must finish on EVE first.
pub mod history;
pub mod ledger;
pub mod parity;

use crate::native_runtime::{Conversation, Cursor, Settled};
use base64::{Engine, engine::general_purpose::STANDARD};
use forge_agent_runtime::{
    engine::{ImportBinding, Phase, State},
    journal::{ImportOutcome, ImportedConversation, Store},
};
use forge_core::{agents::files::Blobs, canonical::javascript_stringify};
use history::{Bytes, Materialized, Stats};
use ledger::{Class, Ledger};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, pool::PoolConnection, postgres::Postgres};
use std::{collections::BTreeMap, sync::Arc};
use uuid::Uuid;

const SCHEMA: &str = include_str!("schema.sql");
const LOCK: i64 = 2026121102;

#[derive(Debug)]
pub struct Error(pub &'static str);
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self("IMPORT_DATABASE_UNAVAILABLE")
    }
}
type Result<T> = std::result::Result<T, Error>;

fn digest() -> String {
    format!("{:x}", Sha256::digest(SCHEMA.as_bytes()))
}
/// Installs the private receipt schema. Explicit, serialized and versioned.
pub async fn install(pool: &PgPool) -> Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(LOCK)
        .execute(&mut *tx)
        .await?;
    sqlx::raw_sql("CREATE SCHEMA IF NOT EXISTS forge_eve_import; CREATE TABLE IF NOT EXISTS forge_eve_import.migrations (version integer PRIMARY KEY, digest text NOT NULL)")
        .execute(&mut *tx).await?;
    let observed: Vec<(i32, String)> =
        sqlx::query_as("SELECT version,digest FROM forge_eve_import.migrations ORDER BY version")
            .fetch_all(&mut *tx)
            .await?;
    if observed.is_empty() {
        sqlx::raw_sql(SCHEMA).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO forge_eve_import.migrations VALUES (1,$1)")
            .bind(digest())
            .execute(&mut *tx)
            .await?;
    } else if observed != [(1, digest())] {
        return Err(Error("IMPORT_SCHEMA_MISMATCH"));
    }
    tx.commit().await?;
    Ok(())
}
pub async fn verify(pool: &PgPool) -> Result<()> {
    let present: bool =
        sqlx::query_scalar("SELECT to_regclass('forge_eve_import.threads') IS NOT NULL")
            .fetch_one(pool)
            .await?;
    if !present {
        return Err(Error("IMPORT_SCHEMA_MISMATCH"));
    }
    let observed: Vec<(i32, String)> =
        sqlx::query_as("SELECT version,digest FROM forge_eve_import.migrations ORDER BY version")
            .fetch_all(pool)
            .await?;
    if observed != [(1, digest())] {
        return Err(Error("IMPORT_SCHEMA_MISMATCH"));
    }
    Ok(())
}

/// Which threads a command visits. Threads are visited in ID order, so a
/// batch's `next` cursor resumes exactly after the last visited thread.
#[derive(Clone, Debug, Default)]
pub struct Selection {
    pub workspace: Option<String>,
    pub threads: Vec<Uuid>,
    pub after: Option<Uuid>,
    pub batch_size: usize,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadReport {
    pub thread_id: Uuid,
    pub workspace_id: String,
    pub class: Class,
    pub action: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub runs: usize,
    pub events: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stats: Option<Stats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parity: Option<String>,
}
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Batch {
    pub threads: Vec<ThreadReport>,
    pub next: Option<Uuid>,
}
impl Batch {
    pub fn counts(&self) -> (BTreeMap<String, usize>, BTreeMap<&'static str, usize>) {
        let mut classes = BTreeMap::new();
        let mut actions = BTreeMap::new();
        for thread in &self.threads {
            *classes
                .entry(
                    serde_json::to_value(thread.class)
                        .ok()
                        .and_then(|v| v.as_str().map(str::to_owned))
                        .unwrap_or_default(),
                )
                .or_default() += 1;
            *actions.entry(thread.action).or_default() += 1;
        }
        (classes, actions)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Dry run: classify and materialize without writing anything.
    Plan,
    Apply,
    Parity,
    Rollback {
        allow_diverged: bool,
    },
}

#[derive(Clone)]
pub struct Importer {
    pub app: PgPool,
    pub runtime: Store,
    /// Attachment bytes. Without them every historical attachment becomes an
    /// explicit placeholder; the operator must opt into that.
    pub blobs: Option<Arc<dyn Blobs>>,
    /// Applying also runs parity for each thread it imports.
    pub verify_after_apply: bool,
}

struct Prepared {
    materialized: Materialized,
    provider: String,
    model: String,
    fingerprint: String,
    head: Uuid,
    completed_ms: i64,
    native_cursor: String,
}

impl Importer {
    pub async fn batch(&self, command: Command, selection: &Selection) -> Result<Batch> {
        let size = selection.batch_size.clamp(1, 1000) as i64;
        let receipts: bool =
            sqlx::query_scalar("SELECT to_regclass('forge_eve_import.threads') IS NOT NULL")
                .fetch_one(&self.app)
                .await?;
        if command != Command::Plan && !receipts {
            return Err(Error("IMPORT_SCHEMA_MISMATCH"));
        }
        let receipt_filter = if receipts {
            "EXISTS(SELECT 1 FROM forge_eve_import.threads r WHERE r.thread_id=t.id)"
        } else {
            "false"
        };
        let ids: Vec<Uuid> = sqlx::query_scalar(&format!(
            "SELECT t.id FROM agent_threads t WHERE ($1::text IS NULL OR t.workspace_id=$1) AND (cardinality($2::uuid[])=0 OR t.id=ANY($2)) AND ($3::uuid IS NULL OR t.id>$3) AND ($4 OR {receipt_filter}) ORDER BY t.id LIMIT $5",
        ))
        .bind(&selection.workspace)
        .bind(&selection.threads)
        .bind(selection.after)
        .bind(matches!(command, Command::Plan | Command::Apply))
        .bind(size)
        .fetch_all(&self.app)
        .await?;
        let mut batch = Batch {
            next: (ids.len() as i64 == size).then(|| *ids.last().unwrap()),
            ..Batch::default()
        };
        for id in ids {
            let report = match command {
                Command::Plan => self.plan(id).await?,
                Command::Apply => self.apply(id).await?,
                Command::Parity => self.parity(id).await?,
                Command::Rollback { allow_diverged } => self.rollback(id, allow_diverged).await?,
            };
            if let Some(report) = report {
                batch.threads.push(report);
            }
        }
        Ok(batch)
    }

    async fn locked(&self, thread: Uuid) -> Result<Option<PoolConnection<Postgres>>> {
        let mut connection = self.app.acquire().await?;
        let acquired: bool =
            sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtextextended($1,$2))")
                .bind(thread.to_string())
                .bind(LOCK)
                .fetch_one(&mut *connection)
                .await?;
        Ok(acquired.then_some(connection))
    }
    async fn unlock(&self, mut connection: PoolConnection<Postgres>, thread: Uuid) {
        let released = sqlx::query("SELECT pg_advisory_unlock(hashtextextended($1,$2))")
            .bind(thread.to_string())
            .bind(LOCK)
            .execute(&mut *connection)
            .await;
        if released.is_err() {
            // Never return a connection that may still hold the session lock.
            connection.detach();
        }
    }

    fn report(ledger: &Ledger, class: Class, action: &'static str) -> ThreadReport {
        ThreadReport {
            thread_id: ledger.thread.id,
            workspace_id: ledger.thread.workspace_id.clone(),
            class,
            action,
            reason: None,
            runs: ledger.runs.len(),
            events: ledger.events.len(),
            stats: None,
            parity: None,
        }
    }

    /// Metadata-only availability for the dry run; bytes are not read.
    fn planned_bytes(ledger: &Ledger) -> Bytes {
        let now = chrono::Utc::now();
        ledger
            .attachments
            .iter()
            .map(|a| {
                let value = if a.deleted_at.is_some() {
                    Err("deleted")
                } else if a.expires_at <= now {
                    Err("expired")
                } else {
                    Ok("A".repeat((a.size_bytes.max(0) as usize).div_ceil(3) * 4))
                };
                (a.id, value)
            })
            .collect()
    }
    async fn resolved_bytes(&self, ledger: &Ledger) -> Bytes {
        let now = chrono::Utc::now();
        let mut bytes = Bytes::new();
        for a in &ledger.attachments {
            let supported =
                a.content_type.starts_with("image/") || a.content_type == "application/pdf";
            let value = if !supported {
                continue;
            } else if a.deleted_at.is_some() {
                Err("deleted")
            } else if a.expires_at <= now {
                Err("expired")
            } else if let Some(blobs) = &self.blobs {
                match blobs
                    .get(&a.storage_reference, forge_core::files::MAX_BYTES)
                    .await
                {
                    Ok(Some(data))
                        if data.len() as u64 == a.size_bytes.max(0) as u64
                            && forge_core::files::checksum(&data) == a.checksum =>
                    {
                        Ok(STANDARD.encode(data))
                    }
                    Ok(Some(_)) => Err("integrity check failed"),
                    _ => Err("content unavailable"),
                }
            } else {
                Err("content unavailable")
            };
            bytes.insert(a.id, value);
        }
        bytes
    }

    /// Materializes and validates exactly what the runtime would store.
    fn prepare(ledger: &Ledger, bytes: &Bytes) -> std::result::Result<Prepared, String> {
        let (provider, model) = ledger.binding().ok_or("model binding unavailable")?;
        let head = ledger.head().ok_or("no runs")?;
        let materialized = history::materialize(ledger, bytes).map_err(|e| e.0.to_owned())?;
        let head_id = head.id.to_string();
        State::imported(
            ImportBinding {
                user: &ledger.thread.created_by_user_id,
                workspace: &ledger.thread.workspace_id,
                run: &head_id,
                provider: &provider,
                model: &model,
            },
            materialized.history.clone(),
            ledger.usage(),
        )
        .map_err(|_| "history rejected by the native request builder")?;
        let fingerprint = history::fingerprint(ledger, &materialized.history, &provider, &model);
        let completed_ms = head
            .completed_at
            .unwrap_or(head.updated_at)
            .timestamp_millis();
        let native_cursor = Cursor {
            conversation_id: ledger.thread.id,
            run_id: head.id,
            previous_run_id: None,
            stream_index: 0,
            deadline_ms: completed_ms,
            admitted: true,
            settled: Some(Settled::Complete),
            conversation: Some(Conversation {
                id: ledger.thread.id,
                head_run_id: head.id,
                generation: 1,
                owner_run_id: head.id,
                owner_next_index: 0,
                owner_deadline: completed_ms,
            }),
            pending_inputs: false,
            delivery_complete: true,
        }
        .encode();
        Ok(Prepared {
            materialized,
            provider,
            model,
            fingerprint,
            head: head.id,
            completed_ms,
            native_cursor,
        })
    }

    async fn plan(&self, id: Uuid) -> Result<Option<ThreadReport>> {
        let mut connection = self.app.acquire().await?;
        let Some(ledger) = ledger::load(&mut connection, id).await? else {
            return Ok(None);
        };
        drop(connection);
        let class = ledger::classify(&ledger);
        if !class.importable() {
            return Ok(Some(Self::report(&ledger, class, action_for(class))));
        }
        let mut report = Self::report(&ledger, class, "would-import");
        match Self::prepare(&ledger, &Self::planned_bytes(&ledger)) {
            Ok(prepared) => report.stats = Some(prepared.materialized.stats),
            Err(reason) => {
                report.class = Class::InvalidHistory;
                report.action = "refused";
                report.reason = Some(reason);
            }
        }
        Ok(Some(report))
    }

    async fn apply(&self, id: Uuid) -> Result<Option<ThreadReport>> {
        let Some(mut lock) = self.locked(id).await? else {
            return Ok(Some(ThreadReport {
                thread_id: id,
                workspace_id: String::new(),
                class: Class::Importable,
                action: "busy",
                reason: Some("another import process holds this thread".into()),
                runs: 0,
                events: 0,
                stats: None,
                parity: None,
            }));
        };
        let result = self.apply_locked(&mut lock, id).await;
        self.unlock(lock, id).await;
        result
    }
    async fn apply_locked(
        &self,
        connection: &mut PoolConnection<Postgres>,
        id: Uuid,
    ) -> Result<Option<ThreadReport>> {
        let Some(ledger) = ledger::load(connection, id).await? else {
            return Ok(None);
        };
        let class = ledger::classify(&ledger);
        if !class.importable() {
            return Ok(Some(Self::report(&ledger, class, action_for(class))));
        }
        let mut report = Self::report(&ledger, class, "imported");
        let bytes = self.resolved_bytes(&ledger).await;
        let prepared = match Self::prepare(&ledger, &bytes) {
            Ok(prepared) => prepared,
            Err(reason) => {
                report.class = Class::InvalidHistory;
                report.action = "refused";
                report.reason = Some(reason);
                return Ok(Some(report));
            }
        };
        let eve_cursor = ledger.thread.runtime_session_id.clone().unwrap();
        let run_count = ledger.runs.len() as i32;
        let stats = json!(prepared.materialized.stats);
        // 1. Record intent and the rollback authority before any runtime write.
        let mut tx = self.app.begin().await?;
        if !Self::unchanged(&mut tx, &ledger).await? {
            report.action = "changed";
            report.reason = Some("the thread changed while it was being read".into());
            return Ok(Some(report));
        }
        sqlx::query("INSERT INTO forge_eve_import.threads(thread_id,workspace_id,user_id,eve_cursor,head_run_id,run_count,native_cursor,fingerprint,attempts,report,state,prepared_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,ARRAY[$8],$9::jsonb,'prepared',clock_timestamp())
            ON CONFLICT(thread_id) DO UPDATE SET eve_cursor=EXCLUDED.eve_cursor,head_run_id=EXCLUDED.head_run_id,run_count=EXCLUDED.run_count,native_cursor=EXCLUDED.native_cursor,fingerprint=EXCLUDED.fingerprint,attempts=CASE WHEN EXCLUDED.fingerprint=ANY(forge_eve_import.threads.attempts) THEN forge_eve_import.threads.attempts ELSE forge_eve_import.threads.attempts||EXCLUDED.fingerprint END,report=EXCLUDED.report,state='prepared',prepared_at=EXCLUDED.prepared_at,imported_at=NULL,rolled_back_at=NULL
            WHERE forge_eve_import.threads.state<>'imported'")
            .bind(id).bind(&ledger.thread.workspace_id).bind(&ledger.thread.created_by_user_id).bind(&eve_cursor)
            .bind(prepared.head).bind(run_count).bind(&prepared.native_cursor).bind(&prepared.fingerprint)
            .bind(javascript_stringify(&stats)).execute(&mut *tx).await?;
        tx.commit().await?;
        // 2. Idempotent runtime write. Only our own earlier attempt may be replaced.
        let imported = ImportedConversation {
            conversation: id,
            run: prepared.head,
            workspace: ledger.thread.workspace_id.clone(),
            user: ledger.thread.created_by_user_id.clone(),
            provider: prepared.provider.clone(),
            model: prepared.model.clone(),
            history: prepared.materialized.history.clone(),
            usage: ledger.usage(),
            fingerprint: prepared.fingerprint.clone(),
            completed_at: chrono::DateTime::from_timestamp_millis(prepared.completed_ms)
                .ok_or(Error("IMPORT_INVALID_TIME"))?,
        };
        let attempts: Vec<String> = sqlx::query_scalar(
            "SELECT unnest(attempts) FROM forge_eve_import.threads WHERE thread_id=$1",
        )
        .bind(id)
        .fetch_all(&self.app)
        .await?;
        match self.runtime.import_conversation(&imported, &attempts).await {
            Ok(ImportOutcome::Created | ImportOutcome::Replaced | ImportOutcome::Unchanged) => {}
            Err(error) => {
                report.action = "failed";
                report.reason = Some(error.0.into());
                return Ok(Some(report));
            }
        }
        // 3. The visible switch: one transaction, only if nothing moved.
        let mut tx = self.app.begin().await?;
        if !Self::unchanged(&mut tx, &ledger).await? {
            report.action = "changed";
            report.reason = Some("the thread changed before the cursor switch".into());
            return Ok(Some(report));
        }
        let receipt: Option<(String, String)> = sqlx::query_as(
            "SELECT state,fingerprint FROM forge_eve_import.threads WHERE thread_id=$1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        if receipt != Some(("prepared".into(), prepared.fingerprint.clone())) {
            report.action = "changed";
            report.reason = Some("another import replaced this receipt".into());
            return Ok(Some(report));
        }
        sqlx::query(
            "UPDATE agent_threads SET runtime_session_id=$2 WHERE id=$1 AND runtime_session_id=$3",
        )
        .bind(id)
        .bind(&prepared.native_cursor)
        .bind(&eve_cursor)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE forge_eve_import.threads SET state='imported',imported_at=clock_timestamp() WHERE thread_id=$1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        report.stats = Some(prepared.materialized.stats);
        if self.verify_after_apply {
            let verified = self.parity_inner(connection, id).await?;
            report.parity = verified.and_then(|r| r.parity);
        }
        Ok(Some(report))
    }

    /// Locks the thread and confirms the cursor, run list and approvals that
    /// the materialized history was built from are still current.
    async fn unchanged(tx: &mut sqlx::PgConnection, ledger: &Ledger) -> Result<bool> {
        let cursor: Option<Option<String>> = sqlx::query_scalar(
            "SELECT runtime_session_id FROM agent_threads WHERE id=$1 FOR UPDATE",
        )
        .bind(ledger.thread.id)
        .fetch_optional(&mut *tx)
        .await?;
        if cursor != Some(ledger.thread.runtime_session_id.clone()) {
            return Ok(false);
        }
        let runs: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT id,state FROM agent_runs WHERE thread_id=$1 ORDER BY created_at,id",
        )
        .bind(ledger.thread.id)
        .fetch_all(&mut *tx)
        .await?;
        let expected: Vec<(Uuid, String)> = ledger
            .runs
            .iter()
            .map(|r| (r.id, r.state.clone()))
            .collect();
        let events: i64 =
            sqlx::query_scalar("SELECT count(*) FROM agent_events WHERE thread_id=$1")
                .bind(ledger.thread.id)
                .fetch_one(&mut *tx)
                .await?;
        let approvals: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM agent_approvals a JOIN agent_runs r ON r.id=a.run_id WHERE r.thread_id=$1 AND a.state IN ('pending','approved')",
        )
        .bind(ledger.thread.id)
        .fetch_one(&mut *tx)
        .await?;
        Ok(runs == expected && events as usize == ledger.events.len() && approvals == 0)
    }

    async fn parity(&self, id: Uuid) -> Result<Option<ThreadReport>> {
        let mut connection = self.app.acquire().await?;
        self.parity_inner(&mut connection, id).await
    }
    async fn parity_inner(
        &self,
        connection: &mut sqlx::PgConnection,
        id: Uuid,
    ) -> Result<Option<ThreadReport>> {
        let Some(ledger) = ledger::load(connection, id).await? else {
            return Ok(None);
        };
        let class = ledger::classify(&ledger);
        let mut report = Self::report(&ledger, class, "verified");
        let Some(receipt) = ledger.receipt.as_ref().filter(|r| r.state == "imported") else {
            report.action = "skipped";
            return Ok(Some(report));
        };
        let (difference, advanced) = match self.check(&ledger, receipt).await {
            Ok(advanced) => (None, advanced),
            Err(difference) => (Some(difference), false),
        };
        report.action = match (&difference, advanced) {
            (Some(_), _) => "mismatch",
            (None, true) => "verified-advanced",
            (None, false) => "verified",
        };
        report.parity = Some(difference.unwrap_or_else(|| "ok".into()));
        report.stats = serde_json::from_value(receipt.report.0.clone()).ok();
        Ok(Some(report))
    }
    /// Returns whether native turns have continued the conversation since.
    async fn check(
        &self,
        ledger: &Ledger,
        receipt: &ledger::Receipt,
    ) -> std::result::Result<bool, String> {
        let thread = &ledger.thread;
        let cursor =
            Cursor::decode(&receipt.native_cursor).ok_or("native cursor does not decode")?;
        let proof = cursor
            .conversation
            .as_ref()
            .ok_or("native cursor has no conversation")?;
        if cursor.conversation_id != thread.id
            || cursor.run_id != receipt.head_run_id
            || proof.head_run_id != receipt.head_run_id
            || proof.owner_run_id != receipt.head_run_id
            || !cursor.admitted
            || !matches!(cursor.settled, Some(Settled::Complete))
        {
            return Err("native cursor does not name the imported head".into());
        }
        let head = self
            .runtime
            .imported_head(
                thread.id,
                receipt.head_run_id,
                &thread.workspace_id,
                &thread.created_by_user_id,
            )
            .await
            .map_err(|e| e.0.to_owned())?
            .ok_or("runtime conversation is missing")?;
        let advanced = head.last_run_id != Some(receipt.head_run_id);
        let current = thread.runtime_session_id.as_deref();
        if !advanced
            && (current != Some(receipt.native_cursor.as_str())
                || head.execution_run_id != Some(receipt.head_run_id)
                || head.generation != 1
                || head.runs != 1)
        {
            return Err("runtime head or application cursor moved without a native turn".into());
        }
        if advanced
            && current
                .and_then(Cursor::decode)
                .is_none_or(|c| c.conversation_id != thread.id)
        {
            return Err("application cursor no longer names this conversation".into());
        }
        if head.managed {
            return Err("runtime conversation is managed".into());
        }
        if !head
            .fingerprint
            .as_deref()
            .is_some_and(|stored| Store::import_fingerprint_matches(stored, &receipt.fingerprint))
        {
            return Err("runtime fingerprint differs from the receipt".into());
        }
        let state = head.state.ok_or("runtime state does not restore")?;
        if state.phase() != Phase::Complete || state.usage() != ledger_usage(ledger, receipt) {
            return Err("runtime state is not a completed head with the ledger usage".into());
        }
        let history = state.continuation_history();
        if history.as_slice() != &state.history()[1..] {
            return Err("runtime history changes on continuation".into());
        }
        let omitted = receipt.report.0["omittedTurns"].as_u64().unwrap_or(0) as usize;
        let expected = parity::ledger(ledger, omitted, receipt.run_count as usize);
        let actual = parity::runtime(&history);
        match parity::compare(&expected, &actual) {
            Some(difference) => Err(difference),
            None => Ok(advanced),
        }
    }

    async fn rollback(&self, id: Uuid, allow_diverged: bool) -> Result<Option<ThreadReport>> {
        let Some(mut lock) = self.locked(id).await? else {
            return Ok(Some(ThreadReport {
                thread_id: id,
                workspace_id: String::new(),
                class: Class::AlreadyImported,
                action: "busy",
                reason: Some("another import process holds this thread".into()),
                runs: 0,
                events: 0,
                stats: None,
                parity: None,
            }));
        };
        let result = self.rollback_locked(&mut lock, id, allow_diverged).await;
        self.unlock(lock, id).await;
        result
    }
    async fn rollback_locked(
        &self,
        connection: &mut PoolConnection<Postgres>,
        id: Uuid,
        allow_diverged: bool,
    ) -> Result<Option<ThreadReport>> {
        let Some(ledger) = ledger::load(connection, id).await? else {
            return Ok(None);
        };
        let class = ledger::classify(&ledger);
        let mut report = Self::report(&ledger, class, "rolled-back");
        let mut tx = self.app.begin().await?;
        let cursor: Option<String> = sqlx::query_scalar(
            "SELECT runtime_session_id FROM agent_threads WHERE id=$1 FOR UPDATE",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        let receipt: Option<(String, String, String, Uuid, i32)> = sqlx::query_as(
            "SELECT state,eve_cursor,native_cursor,head_run_id,run_count FROM forge_eve_import.threads WHERE thread_id=$1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((state, eve_cursor, native_cursor, head, run_count)) = receipt else {
            report.action = "skipped";
            return Ok(Some(report));
        };
        if state != "imported" {
            report.action = "skipped";
            report.reason = Some(format!("receipt is {state}"));
            return Ok(Some(report));
        }
        // The ledger was read before this transaction; any run created or
        // moved since then means the in-flight check below is stale.
        let states: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT id,state::text FROM agent_runs WHERE thread_id=$1 ORDER BY created_at,id",
        )
        .bind(id)
        .fetch_all(&mut *tx)
        .await?;
        let loaded: Vec<(Uuid, String)> = ledger
            .runs
            .iter()
            .map(|r| (r.id, r.state.clone()))
            .collect();
        if states != loaded {
            report.action = "changed";
            report.reason = Some("the thread changed during rollback; run it again".into());
            return Ok(Some(report));
        }
        if let Some(open) = ledger::in_flight(&ledger) {
            report.class = open;
            report.action = "refused";
            report.reason = Some("a run, approval or question is still open".into());
            return Ok(Some(report));
        }
        let diverged =
            cursor.as_deref() != Some(native_cursor.as_str()) || states.len() != run_count as usize;
        if diverged && !allow_diverged {
            report.action = "refused";
            report.reason =
                Some("native turns continued this conversation; EVE would not see them".into());
            return Ok(Some(report));
        }
        sqlx::query("UPDATE agent_threads SET runtime_session_id=$2 WHERE id=$1")
            .bind(id)
            .bind(&eve_cursor)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE forge_eve_import.threads SET state='rolled-back',rolled_back_at=clock_timestamp() WHERE thread_id=$1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        if diverged {
            report.action = "rolled-back-diverged";
        }
        // The runtime copy is now unreferenced. Remove it unless native turns
        // continued it; a later import replaces whatever remains.
        let discarded = self
            .runtime
            .discard_import(
                id,
                head,
                &ledger.thread.workspace_id,
                &ledger.thread.created_by_user_id,
            )
            .await
            .unwrap_or(false);
        if !discarded {
            report.reason = Some("runtime history retained".into());
        }
        Ok(Some(report))
    }
}

fn ledger_usage(ledger: &Ledger, receipt: &ledger::Receipt) -> (u64, u64) {
    ledger
        .runs
        .iter()
        .take(receipt.run_count as usize)
        .fold((0, 0), |(i, o), run| {
            (
                i + run.input_tokens.max(0) as u64,
                o + run.output_tokens.max(0) as u64,
            )
        })
}
fn action_for(class: Class) -> &'static str {
    if class.refused() {
        "refused"
    } else {
        "skipped"
    }
}
/// Renders a summary line for a set of batches.
pub fn summary(command: &str, batches: &[Batch]) -> Value {
    let mut classes: BTreeMap<String, usize> = BTreeMap::new();
    let mut actions: BTreeMap<&str, usize> = BTreeMap::new();
    let mut totals = Stats::default();
    for batch in batches {
        let (c, a) = batch.counts();
        for (k, v) in c {
            *classes.entry(k).or_default() += v;
        }
        for (k, v) in a {
            *actions.entry(k).or_default() += v;
        }
        for stats in batch.threads.iter().filter_map(|t| t.stats.as_ref()) {
            totals.turns += stats.turns;
            totals.omitted_turns += stats.omitted_turns;
            totals.messages += stats.messages;
            totals.tool_calls += stats.tool_calls;
            totals.unresolved_calls += stats.unresolved_calls;
            totals.unanswered_questions += stats.unanswered_questions;
            totals.denied_calls += stats.denied_calls;
            totals.attachments_inline += stats.attachments_inline;
            totals.attachments_omitted += stats.attachments_omitted;
            totals.text_bytes += stats.text_bytes;
            totals.attachment_bytes += stats.attachment_bytes;
        }
    }
    let threads: usize = batches.iter().map(|b| b.threads.len()).sum();
    json!({"command":command,"summary":true,"threads":threads,"classes":classes,"actions":actions,"totals":totals})
}
