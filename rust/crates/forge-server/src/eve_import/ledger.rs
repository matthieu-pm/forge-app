//! Reads one thread's application state and decides whether it can move to
//! the native runtime. Every decision uses only the application database.
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct ThreadRow {
    pub id: Uuid,
    pub workspace_id: String,
    pub created_by_user_id: String,
    pub runtime_kind: String,
    pub runtime_session_id: Option<String>,
}
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct RunRow {
    pub id: Uuid,
    pub state: String,
    pub provider: Option<String>,
    pub resolved_model_id: Option<String>,
    pub input_tokens: i32,
    pub output_tokens: i32,
    pub completed_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
}
#[derive(Clone, Debug)]
pub struct EventRow {
    pub run_id: Uuid,
    pub source: String,
    pub kind: String,
    pub payload: Value,
}
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct AttachmentRow {
    pub id: Uuid,
    pub content_type: String,
    pub size_bytes: i32,
    pub storage_reference: String,
    pub checksum: String,
    pub expires_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
}
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct Receipt {
    pub eve_cursor: String,
    pub head_run_id: Uuid,
    pub run_count: i32,
    pub native_cursor: String,
    pub fingerprint: String,
    pub report: sqlx::types::Json<Value>,
    pub state: String,
}
pub struct Ledger {
    pub thread: ThreadRow,
    pub runs: Vec<RunRow>,
    pub events: Vec<EventRow>,
    pub attachments: Vec<AttachmentRow>,
    pub open_approvals: i64,
    pub loop_owned: bool,
    pub hosted_pinned: bool,
    pub receipt: Option<Receipt>,
}
impl Ledger {
    pub fn usage(&self) -> (u64, u64) {
        self.runs.iter().fold((0, 0), |(i, o), run| {
            (
                i + run.input_tokens.max(0) as u64,
                o + run.output_tokens.max(0) as u64,
            )
        })
    }
    pub fn head(&self) -> Option<&RunRow> {
        self.runs.last()
    }
    /// The model binding of the latest run that was routed.
    pub fn binding(&self) -> Option<(String, String)> {
        self.runs.iter().rev().find_map(|run| {
            Some((
                run.provider.clone().filter(|p| !p.is_empty())?,
                run.resolved_model_id.clone().filter(|m| !m.is_empty())?,
            ))
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Class {
    /// Has an EVE session and can be imported now.
    Importable,
    /// A previous attempt stopped before committing; importing again resumes it.
    Resumable,
    /// Rolled back earlier; importing again replaces the unreferenced runtime copy.
    RolledBack,
    AlreadyImported,
    /// No runtime session yet; the native client starts it fresh.
    NoSession,
    /// Already a native conversation (never on EVE, or switched by the app).
    Native,
    NotEve,
    /// Loop occurrences do not continue as conversations.
    Loop,
    /// Pinned to managed native delivery.
    Managed,
    /// A run is still executing. Finish or cancel it on EVE first.
    ActiveRun,
    /// An approval or question is waiting. Resolve it on EVE first.
    PendingInput,
    InvalidCursor,
    InvalidHistory,
    /// Imported, but the thread's cursor changed outside this tool.
    Diverged,
}
impl Class {
    pub fn importable(self) -> bool {
        matches!(self, Self::Importable | Self::Resumable | Self::RolledBack)
    }
    pub fn refused(self) -> bool {
        matches!(
            self,
            Self::ActiveRun
                | Self::PendingInput
                | Self::InvalidCursor
                | Self::InvalidHistory
                | Self::Diverged
        )
    }
}

pub(super) async fn load(
    connection: &mut PgConnection,
    thread: Uuid,
) -> Result<Option<Ledger>, sqlx::Error> {
    let Some(thread) = sqlx::query_as::<_, ThreadRow>(
        "SELECT id,workspace_id,created_by_user_id,runtime_kind,runtime_session_id FROM agent_threads WHERE id=$1",
    )
    .bind(thread)
    .fetch_optional(&mut *connection)
    .await?
    else {
        return Ok(None);
    };
    let runs = sqlx::query_as::<_, RunRow>(
        "SELECT id,state,requested_selection->>'provider' AS provider,resolved_model_id,input_tokens,output_tokens,completed_at,updated_at FROM agent_runs WHERE thread_id=$1 ORDER BY created_at,id",
    )
    .bind(thread.id)
    .fetch_all(&mut *connection)
    .await?;
    let rows: Vec<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT e.run_id,e.source,e.type,e.payload_json::text FROM agent_events e JOIN agent_runs r ON r.id=e.run_id WHERE e.thread_id=$1 ORDER BY r.created_at,r.id,e.sequence",
    )
    .bind(thread.id)
    .fetch_all(&mut *connection)
    .await?;
    let events = rows
        .into_iter()
        .map(|(run_id, source, kind, payload)| EventRow {
            run_id,
            source,
            kind,
            payload: forge_core::json::parse(&payload).unwrap_or(Value::Null),
        })
        .collect::<Vec<_>>();
    let ids: Vec<Uuid> = events
        .iter()
        .filter(|e| e.kind == "run.created")
        .filter_map(|e| e.payload["attachments"].as_array())
        .flatten()
        .filter_map(|a| a["id"].as_str().and_then(|id| Uuid::parse_str(id).ok()))
        .collect();
    let attachments = sqlx::query_as::<_, AttachmentRow>(
        "SELECT id,content_type,size_bytes,storage_reference,checksum,expires_at,deleted_at FROM agent_attachments WHERE id=ANY($1) AND workspace_id=$2 AND user_id=$3",
    )
    .bind(&ids)
    .bind(&thread.workspace_id)
    .bind(&thread.created_by_user_id)
    .fetch_all(&mut *connection)
    .await?;
    let open_approvals: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM agent_approvals a JOIN agent_runs r ON r.id=a.run_id WHERE r.thread_id=$1 AND a.state IN ('pending','approved')",
    )
    .bind(thread.id)
    .fetch_one(&mut *connection)
    .await?;
    let loop_owned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM loop_runs WHERE thread_id=$1) OR EXISTS(SELECT 1 FROM agent_runs WHERE thread_id=$1 AND requested_selection ? 'loopRunId')",
    )
    .bind(thread.id)
    .fetch_one(&mut *connection)
    .await?;
    let hosted: bool = sqlx::query_scalar("SELECT to_regclass('forge_hosted.threads') IS NOT NULL")
        .fetch_one(&mut *connection)
        .await?;
    let hosted_pinned = hosted
        && sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM forge_hosted.threads WHERE thread_id=$1)",
        )
        .bind(thread.id)
        .fetch_one(&mut *connection)
        .await?;
    let receipts: bool =
        sqlx::query_scalar("SELECT to_regclass('forge_eve_import.threads') IS NOT NULL")
            .fetch_one(&mut *connection)
            .await?;
    let receipt = if receipts {
        sqlx::query_as::<_, Receipt>(
            "SELECT eve_cursor,head_run_id,run_count,native_cursor,fingerprint,report,state FROM forge_eve_import.threads WHERE thread_id=$1",
        )
        .bind(thread.id)
        .fetch_optional(&mut *connection)
        .await?
    } else {
        None
    };
    Ok(Some(Ledger {
        thread,
        runs,
        events,
        attachments,
        open_approvals,
        loop_owned,
        hosted_pinned,
        receipt,
    }))
}

fn active(state: &str) -> bool {
    matches!(state, "created" | "connecting" | "running" | "reconnecting")
}
/// A superseded question: EVE's composer reply answered it in a later run, so
/// the application's public waiting row intentionally remains unchanged.
fn superseded_question(ledger: &Ledger, run: Uuid) -> bool {
    let events: Vec<_> = ledger.events.iter().filter(|e| e.run_id == run).collect();
    let resolved = events
        .iter()
        .rposition(|e| e.kind == "approval.resolved")
        .map_or(0, |i| i + 1);
    let open: Vec<_> = events[resolved..]
        .iter()
        .filter(|e| e.kind == "run.waiting" || e.kind == "approval.requested")
        .collect();
    !open.is_empty()
        && open.iter().all(|e| {
            let request = &e.payload["request"];
            e.source == "eve"
                && e.kind == "run.waiting"
                && e.payload["reason"] == "input-required"
                && request["action"]["toolName"] == "ask_question"
                && matches!(request["display"].as_str(), Some("text" | "select"))
        })
}

/// Work the thread still owes its user: a running turn, or an approval or
/// question that is not a superseded EVE question. Import and rollback both
/// refuse these, so either side finishes them on the runtime that asked.
pub(super) fn in_flight(ledger: &Ledger) -> Option<Class> {
    if ledger.runs.iter().any(|run| active(&run.state)) {
        return Some(Class::ActiveRun);
    }
    let head = ledger.head().map(|r| r.id);
    let waiting = ledger.runs.iter().any(|run| {
        run.state == "waiting-for-approval"
            && (Some(run.id) == head || !superseded_question(ledger, run.id))
    });
    (ledger.open_approvals > 0 || waiting).then_some(Class::PendingInput)
}

/// Classifies without writing. The order matters: ownership and protocol
/// first, then in-flight work, then the cursor itself.
pub fn classify(ledger: &Ledger) -> Class {
    let thread = &ledger.thread;
    let cursor = thread.runtime_session_id.as_deref();
    if let Some(receipt) = &ledger.receipt {
        match receipt.state.as_str() {
            "imported" if cursor == Some(receipt.native_cursor.as_str()) => {
                return Class::AlreadyImported;
            }
            "imported" => return Class::Diverged,
            _ => {}
        }
    }
    if thread.runtime_kind != "eve" {
        return Class::NotEve;
    }
    if ledger.loop_owned {
        return Class::Loop;
    }
    if ledger.hosted_pinned {
        return Class::Managed;
    }
    let Some(cursor) = cursor else {
        return Class::NoSession;
    };
    if cursor.starts_with("native-v1.") {
        return Class::Native;
    }
    if let Some(class) = in_flight(ledger) {
        return class;
    }
    if forge_core::agents::eve::Cursor::decode(cursor).is_none() {
        return Class::InvalidCursor;
    }
    if ledger.runs.is_empty() || ledger.binding().is_none() {
        return Class::InvalidHistory;
    }
    match ledger.receipt.as_ref().map(|r| r.state.as_str()) {
        Some("prepared") => Class::Resumable,
        Some("rolled-back") => Class::RolledBack,
        _ => Class::Importable,
    }
}
