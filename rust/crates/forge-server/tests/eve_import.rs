//! Milestone 5b: EVE conversation import. Every database here is a disposable
//! local cluster created by the PostgreSQL milestone runner.
#[path = "support/native_runtime.rs"]
#[allow(dead_code)] // Reuse the real HTTP/worker fixture without every model mode.
mod support;

use async_trait::async_trait;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{Duration, Utc};
use forge_core::{
    agents::{
        eve,
        files::Blobs,
        runtime::{Checkpoint, Context, Error, Identity, Runtime},
    },
    files::UploadError,
};
use forge_server::{
    eve_import::{
        self, Batch, Command, Importer, Selection,
        history::{self, OMITTED_MARKER, UNKNOWN_OUTCOME},
        ledger::{Class, EventRow, Ledger, RunRow, ThreadRow},
    },
    native_runtime::{Cursor, NativeRuntime, Settled},
};
use futures_util::StreamExt;
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use support::{Fixture, Mode};
use uuid::Uuid;

#[derive(Default)]
struct Memory(Mutex<HashMap<String, Vec<u8>>>);
#[async_trait]
impl Blobs for Memory {
    async fn put(&self, reference: &str, bytes: Vec<u8>) -> Result<(), UploadError> {
        self.0.lock().unwrap().insert(reference.into(), bytes);
        Ok(())
    }
    async fn get(&self, reference: &str, _: usize) -> Result<Option<Vec<u8>>, UploadError> {
        Ok(self.0.lock().unwrap().get(reference).cloned())
    }
    async fn delete(&self, reference: &str) -> Result<(), UploadError> {
        self.0.lock().unwrap().remove(reference);
        Ok(())
    }
}

async fn app() -> PgPool {
    let url = std::env::var("FORGE_RUST_EVE_IMPORT_TEST_DATABASE_URL")
        .expect("Use the disposable PostgreSQL milestone runner");
    let parsed = url::Url::parse(&url).unwrap();
    assert_eq!(parsed.host_str(), Some("127.0.0.1"));
    assert_eq!(parsed.path(), "/forge_rust_eve_import");
    let pool = PgPoolOptions::new()
        .max_connections(8)
        .connect(&url)
        .await
        .unwrap();
    eve_import::install(&pool).await.unwrap();
    eve_import::verify(&pool).await.unwrap();
    pool
}

/// One owner (workspace + user) per test keeps batch scans isolated.
struct Seed {
    pool: PgPool,
    workspace: String,
    user: String,
    clock: Mutex<i64>,
}
impl Seed {
    async fn new(pool: &PgPool) -> Self {
        let user = Uuid::new_v4().to_string();
        let workspace = Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO \"user\"(id,name,email,email_verified) VALUES($1,'Import fixture',$2,true)")
            .bind(&user).bind(format!("{user}@example.test")).execute(pool).await.unwrap();
        sqlx::query("INSERT INTO organization(id,name,slug) VALUES($1,'Import fixture',$1)")
            .bind(&workspace)
            .execute(pool)
            .await
            .unwrap();
        Self {
            pool: pool.clone(),
            workspace,
            user,
            clock: Mutex::new(0),
        }
    }
    fn tick(&self) -> chrono::DateTime<Utc> {
        let mut clock = self.clock.lock().unwrap();
        *clock += 1;
        "2026-10-01T00:00:00Z"
            .parse::<chrono::DateTime<Utc>>()
            .unwrap()
            + Duration::seconds(*clock)
    }
    fn selection(&self) -> Selection {
        Selection {
            workspace: Some(self.workspace.clone()),
            batch_size: 100,
            ..Selection::default()
        }
    }
    async fn thread(&self, kind: &str, cursor: Option<String>) -> Thread {
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO agent_threads(id,workspace_id,created_by_user_id,title,runtime_kind,runtime_session_id) VALUES($1,$2,$3,'Import fixture',$4,$5)")
            .bind(id).bind(&self.workspace).bind(&self.user).bind(kind).bind(&cursor).execute(&self.pool).await.unwrap();
        Thread {
            id,
            session: format!("eve-session-{id}"),
            sequences: Mutex::new(HashMap::new()),
            index: Mutex::new(0),
        }
    }
    async fn eve_thread(&self) -> Thread {
        let mut thread = self.thread("eve", None).await;
        thread.session = format!("eve-session-{}", thread.id);
        let cursor = eve::Cursor {
            session_id: thread.session.clone(),
            continuation_token: None,
            stream_index: 42,
        }
        .encode();
        sqlx::query("UPDATE agent_threads SET runtime_session_id=$2 WHERE id=$1")
            .bind(thread.id)
            .bind(cursor)
            .execute(&self.pool)
            .await
            .unwrap();
        thread
    }
    /// A run plus its `run.created` event, like the coordinator writes it.
    async fn run(&self, thread: &Thread, state: &str, message: &str, attachments: Value) -> Uuid {
        let id = Uuid::new_v4();
        let at = self.tick();
        sqlx::query("INSERT INTO agent_runs(id,thread_id,initiated_by_user_id,state,execution_kind,requested_selection,resolved_model_id,input_tokens,output_tokens,created_at,updated_at,completed_at) VALUES($1,$2,$3,$4,'forge-native',$5,'fixture-model',120,30,$6,$6,CASE WHEN $4 IN ('completed','failed','cancelled') THEN $6 END)")
            .bind(id).bind(thread.id).bind(&self.user).bind(state)
            .bind(json!({"mode":"auto","provider":"openai","billingMode":"forge-managed"}))
            .bind(at).execute(&self.pool).await.unwrap();
        let ids: Vec<Value> = attachments
            .as_array()
            .map(|a| a.iter().map(|a| a["id"].clone()).collect())
            .unwrap_or_default();
        self.forge(
            thread,
            id,
            "run.created",
            json!({"message":message,"attachmentIds":ids,"attachments":attachments}),
        )
        .await;
        id
    }
    async fn insert(
        &self,
        thread: &Thread,
        run: Uuid,
        source: &str,
        id: String,
        kind: &str,
        payload: Value,
    ) {
        let sequence = {
            let mut sequences = thread.sequences.lock().unwrap();
            let next = sequences.entry(run).or_insert(0);
            *next += 1;
            *next
        };
        sqlx::query("INSERT INTO agent_events(thread_id,run_id,source,source_event_id,sequence,type,payload_json,occurred_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)")
            .bind(thread.id).bind(run).bind(source).bind(id).bind(sequence).bind(kind).bind(payload).bind(self.tick())
            .execute(&self.pool).await.unwrap();
    }
    async fn forge(&self, thread: &Thread, run: Uuid, kind: &str, payload: Value) {
        self.insert(
            thread,
            run,
            "forge",
            format!("{run}:{kind}:{}", Uuid::new_v4()),
            kind,
            payload,
        )
        .await;
    }
    /// EVE wire events go through the production normalizer before storage.
    async fn eve(&self, thread: &Thread, run: Uuid, wire: Value) {
        let index = {
            let mut index = thread.index.lock().unwrap();
            *index += 1;
            *index
        };
        for event in eve::normalize(wire, &thread.session, Some(index as f64)).unwrap() {
            self.insert(
                thread,
                run,
                "eve",
                event["sourceEventId"].as_str().unwrap().into(),
                event["type"].as_str().unwrap(),
                event["payload"].clone(),
            )
            .await;
        }
    }
    async fn say(&self, thread: &Thread, run: Uuid, step: u32, text: &str) {
        self.eve(thread, run, json!({"type":"message.completed","data":{"turnId":run,"stepIndex":step,"message":text,"finishReason":"stop"}}))
            .await;
    }
    async fn call(&self, thread: &Thread, run: Uuid, id: &str, tool: &str, input: Value) {
        self.eve(thread, run, json!({"type":"actions.requested","data":{"actions":[{"callId":id,"kind":"tool-call","toolName":tool,"input":input}]}}))
            .await;
    }
    async fn result(
        &self,
        thread: &Thread,
        run: Uuid,
        id: &str,
        tool: &str,
        status: &str,
        output: Value,
    ) {
        self.eve(thread, run, json!({"type":"action.result","data":{"status":status,"result":{"callId":id,"kind":"tool-call","toolName":tool,"output":output}}}))
            .await;
    }
    async fn attachment(
        &self,
        blobs: &Memory,
        name: &str,
        content_type: &str,
        bytes: &[u8],
        expired: bool,
    ) -> Value {
        let id = Uuid::new_v4();
        let reference = format!("agent-attachments/{id}");
        let checksum = forge_core::files::checksum(bytes);
        blobs
            .0
            .lock()
            .unwrap()
            .insert(reference.clone(), bytes.to_vec());
        sqlx::query("INSERT INTO agent_attachments(id,workspace_id,user_id,name,content_type,size_bytes,storage_reference,checksum,expires_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,clock_timestamp()+CASE WHEN $9 THEN interval '-1 day' ELSE interval '1 day' END)")
            .bind(id).bind(&self.workspace).bind(&self.user).bind(name).bind(content_type).bind(bytes.len() as i32).bind(&reference).bind(&checksum).bind(expired)
            .execute(&self.pool).await.unwrap();
        json!({"id":id,"name":name,"contentType":content_type,"sizeBytes":bytes.len(),"checksum":checksum})
    }
    async fn cursor(&self, thread: Uuid) -> Option<String> {
        sqlx::query_scalar("SELECT runtime_session_id FROM agent_threads WHERE id=$1")
            .bind(thread)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
    async fn receipt(&self, thread: Uuid) -> Option<String> {
        sqlx::query_scalar("SELECT state FROM forge_eve_import.threads WHERE thread_id=$1")
            .bind(thread)
            .fetch_optional(&self.pool)
            .await
            .unwrap()
    }
}
struct Thread {
    id: Uuid,
    session: String,
    sequences: Mutex<HashMap<Uuid, i32>>,
    index: Mutex<u32>,
}

fn importer(app: &PgPool, f: &Fixture, blobs: Option<Arc<Memory>>) -> Importer {
    Importer {
        app: app.clone(),
        runtime: f.store.clone(),
        blobs: blobs.map(|b| b as Arc<dyn Blobs>),
        verify_after_apply: true,
    }
}
async fn all(importer: &Importer, command: Command, seed: &Seed) -> Vec<eve_import::ThreadReport> {
    let mut selection = seed.selection();
    selection.batch_size = 2;
    let mut threads = vec![];
    loop {
        let batch: Batch = importer.batch(command, &selection).await.unwrap();
        threads.extend(batch.threads);
        selection.after = batch.next;
        if selection.after.is_none() {
            return threads;
        }
    }
}
fn find(reports: &[eve_import::ThreadReport], id: Uuid) -> &eve_import::ThreadReport {
    reports.iter().find(|r| r.thread_id == id).unwrap()
}
async fn runtime_runs(f: &Fixture, thread: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM forge_runtime.sessions WHERE conversation_id=$1")
        .bind(thread)
        .fetch_one(f.store.pool())
        .await
        .unwrap()
}

#[derive(Default)]
struct Saved(Mutex<Vec<String>>);
#[async_trait]
impl Checkpoint for Saved {
    async fn save(&self, cursor: String) -> Result<(), Error> {
        assert!(Cursor::decode(&cursor).is_some());
        self.0.lock().unwrap().push(cursor);
        Ok(())
    }
    async fn clear(&self) -> Result<(), Error> {
        self.0.lock().unwrap().clear();
        Ok(())
    }
}
/// Starts a native turn exactly as the application would for this thread.
async fn native_turn(
    f: &Fixture,
    seed: &Seed,
    thread: Uuid,
    message: &str,
) -> (Vec<Value>, String) {
    let runtime = NativeRuntime::new(f.options()).unwrap();
    let saved = Arc::new(Saved::default());
    let context = Context {
        thread_id: thread.to_string(),
        run_id: Uuid::new_v4().to_string(),
        identity: Identity {
            workspace_id: seed.workspace.clone(),
            user_id: seed.user.clone(),
            workspace_role: "owner".into(),
        },
        model: json!({"connectionId":Uuid::new_v4(),"provider":"anthropic","modelId":"fixture-model"}),
        reasoning_effort: "medium".into(),
        deadline_ms: Utc::now().timestamp_millis() + 120_000,
        runtime_session_id: seed.cursor(thread).await,
        correlation_id: None,
        checkpoint: saved.clone(),
    };
    let events: Vec<Value> = runtime
        .start(context, message.into(), vec![])
        .collect::<Vec<_>>()
        .await
        .into_iter()
        .map(Result::unwrap)
        .collect();
    let cursor = saved.0.lock().unwrap().last().unwrap().clone();
    sqlx::query("UPDATE agent_threads SET runtime_session_id=$2 WHERE id=$1")
        .bind(thread)
        .bind(&cursor)
        .execute(&seed.pool)
        .await
        .unwrap();
    (events, cursor)
}

/// Builds the richest single conversation: tools, attachments, approvals,
/// a superseded question, a child agent, program calls, failure and cancel.
async fn kitchen_sink(seed: &Seed, blobs: &Memory) -> Thread {
    let thread = seed.eve_thread().await;
    let png = seed
        .attachment(
            blobs,
            "diagram.png",
            "image/png",
            b"\x89PNG fixture bytes",
            false,
        )
        .await;
    let pdf = seed
        .attachment(blobs, "old.pdf", "application/pdf", b"%PDF expired", true)
        .await;
    let txt = seed
        .attachment(blobs, "notes.txt", "text/plain", b"plain notes", false)
        .await;
    let r1 = seed
        .run(
            &thread,
            "completed",
            "Plan the marigold release",
            json!([png, pdf, txt]),
        )
        .await;
    seed.say(&thread, r1, 0, "I'll look at the team.").await;
    seed.call(
        &thread,
        r1,
        "call-team",
        "get_team",
        json!({"slug":"forge"}),
    )
    .await;
    seed.result(
        &thread,
        r1,
        "call-team",
        "get_team",
        "completed",
        json!({"type":"json","value":{"name":"Forge"}}),
    )
    .await;
    seed.say(&thread, r1, 1, "The team is Forge.").await;
    seed.eve(
        &thread,
        r1,
        json!({"type":"step.completed","data":{"usage":{"inputTokens":100,"outputTokens":20}}}),
    )
    .await;

    let r2 = seed
        .run(
            &thread,
            "completed",
            "Rename it, then try the risky change",
            json!([]),
        )
        .await;
    seed.call(
        &thread,
        r2,
        "call-rename",
        "update_team",
        json!({"slug":"forge","settings":{"name":"Marigold"}}),
    )
    .await;
    seed.eve(&thread, r2, json!({"type":"input.requested","data":{"requests":[{"requestId":Uuid::new_v4(),"prompt":"Allow rename?","display":"confirmation","action":{"callId":"call-rename","kind":"tool-call","toolName":"update_team","input":{"slug":"forge","settings":{"name":"Marigold"}}},"options":[{"id":"approve","label":"Approve"},{"id":"deny","label":"Deny"}]}]}})).await;
    seed.forge(
        &thread,
        r2,
        "approval.resolved",
        json!({"decision":"approved"}),
    )
    .await;
    seed.result(
        &thread,
        r2,
        "call-rename",
        "update_team",
        "completed",
        json!({"type":"json","value":{"ok":true}}),
    )
    .await;
    seed.call(
        &thread,
        r2,
        "call-risky",
        "update_team",
        json!({"slug":"forge","settings":{"name":"Risky"}}),
    )
    .await;
    seed.forge(
        &thread,
        r2,
        "approval.resolved",
        json!({"decision":"denied"}),
    )
    .await;
    seed.result(
        &thread,
        r2,
        "call-risky",
        "update_team",
        "rejected",
        json!({"type":"json","value":null}),
    )
    .await;
    seed.call(
        &thread,
        r2,
        "call-program",
        "execute_program",
        json!({"code":"await teams.get()"}),
    )
    .await;
    seed.result(&thread, r2, "call-program", "execute_program", "completed", json!({"type":"json","value":{"calls":[{"capabilityId":"teams.get","input":{"slug":"forge"},"result":{"ok":true}}]}})).await;
    seed.call(
        &thread,
        r2,
        "call-artifact",
        "create_artifact",
        json!({"name":"plan.md"}),
    )
    .await;
    seed.result(
        &thread,
        r2,
        "call-artifact",
        "create_artifact",
        "completed",
        json!({"type":"json","value":{"id":"artifact-1","name":"plan.md"}}),
    )
    .await;
    seed.say(&thread, r2, 3, "Renamed; the risky change was denied.")
        .await;

    // A question left waiting in the public model and answered by the next
    // composer turn, exactly as the reference application records it.
    let r3 = seed
        .run(&thread, "waiting-for-approval", "Which option?", json!([]))
        .await;
    seed.call(
        &thread,
        r3,
        "call-question",
        "ask_question",
        json!({"prompt":"A or B?","options":[{"id":"a","label":"A"},{"id":"b","label":"B"}]}),
    )
    .await;
    seed.eve(&thread, r3, json!({"type":"input.requested","data":{"requests":[{"requestId":Uuid::new_v4(),"kind":"question","prompt":"A or B?","display":"select","action":{"callId":"call-question","kind":"tool-call","toolName":"ask_question","input":{"prompt":"A or B?"}},"options":[{"id":"a","label":"A"},{"id":"b","label":"B"}]}]}})).await;

    let r4 = seed.run(&thread, "completed", "B", json!([])).await;
    seed.result(
        &thread,
        r4,
        "call-question",
        "ask_question",
        "completed",
        json!({"type":"json","value":{"answer":"b"}}),
    )
    .await;
    seed.say(&thread, r4, 0, "Going with B.").await;
    seed.call(
        &thread,
        r4,
        "call-child",
        "agent",
        json!({"message":"Summarize the plan"}),
    )
    .await;
    seed.result(
        &thread,
        r4,
        "call-child",
        "agent",
        "completed",
        json!({"type":"text","value":"Child summary."}),
    )
    .await;
    seed.say(&thread, r4, 1, "The child agent summarized it.")
        .await;

    let r5 = seed
        .run(&thread, "failed", "Run the build", json!([]))
        .await;
    seed.call(&thread, r5, "call-build", "bash", json!({"command":"make"}))
        .await;
    seed.eve(&thread, r5, json!({"type":"turn.failed","data":{}}))
        .await;

    let r6 = seed
        .run(&thread, "cancelled", "Explain it", json!([]))
        .await;
    seed.eve(&thread, r6, json!({"type":"message.appended","data":{"turnId":r6,"stepIndex":0,"messageDelta":"Partial ans"}})).await;
    seed.eve(
        &thread,
        r6,
        json!({"type":"message.appended","data":{"turnId":r6,"stepIndex":0,"messageDelta":"wer"}}),
    )
    .await;
    seed.eve(&thread, r6, json!({"type":"turn.cancelled","data":{}}))
        .await;
    thread
}

#[tokio::test]
async fn imports_rich_history_with_parity_and_continues_on_the_native_runtime() {
    let pool = app().await;
    let f = Fixture::new(Mode::Finish, false).await;
    let seed = Seed::new(&pool).await;
    let blobs = Arc::new(Memory::default());
    let thread = kitchen_sink(&seed, &blobs).await;
    let eve_cursor = seed.cursor(thread.id).await.unwrap();
    let importer = importer(&pool, &f, Some(blobs.clone()));

    // Dry run: classification and counts, and no writes anywhere.
    let plan = all(&importer, Command::Plan, &seed).await;
    let report = find(&plan, thread.id);
    assert_eq!(
        (report.class, report.action),
        (Class::Importable, "would-import")
    );
    assert_eq!(report.runs, 6);
    let stats = report.stats.as_ref().unwrap();
    assert_eq!(stats.turns, 6);
    assert_eq!(stats.omitted_turns, 0);
    assert_eq!(stats.tool_calls, 8);
    assert_eq!(stats.unresolved_calls, 1);
    assert_eq!(stats.denied_calls, 1);
    assert_eq!(
        (stats.attachments_inline, stats.attachments_omitted),
        (1, 2)
    );
    assert_eq!(
        seed.cursor(thread.id).await.as_deref(),
        Some(eve_cursor.as_str())
    );
    assert_eq!(seed.receipt(thread.id).await, None);
    assert_eq!(runtime_runs(&f, thread.id).await, 0);

    let applied = all(&importer, Command::Apply, &seed).await;
    let report = find(&applied, thread.id);
    assert_eq!(report.action, "imported", "{report:?}");
    assert_eq!(report.parity.as_deref(), Some("ok"));
    assert_eq!(seed.receipt(thread.id).await.as_deref(), Some("imported"));
    let native = seed.cursor(thread.id).await.unwrap();
    let cursor = Cursor::decode(&native).unwrap();
    let head: Uuid = sqlx::query_scalar(
        "SELECT id FROM agent_runs WHERE thread_id=$1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(thread.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((cursor.conversation_id, cursor.run_id), (thread.id, head));
    assert!(cursor.admitted && matches!(cursor.settled, Some(Settled::Complete)));

    // The stored history: exact shape for the key cases.
    let stored = f
        .store
        .imported_head(thread.id, head, &seed.workspace, &seed.user)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (stored.runs, stored.generation, stored.managed),
        (1, 1, false)
    );
    let state = stored.state.unwrap();
    assert_eq!(state.usage(), (720, 180));
    let history = state.continuation_history();
    let user = &history[0]["content"];
    assert_eq!(
        user[0],
        json!({"type":"text","text":"Plan the marigold release"})
    );
    assert_eq!(user[1]["type"], "file");
    assert_eq!(
        user[1]["data"]["data"],
        STANDARD.encode(b"\x89PNG fixture bytes")
    );
    assert!(
        user[2]["text"]
            .as_str()
            .unwrap()
            .contains("old.pdf (application/pdf, 12 bytes). Reason: expired.")
    );
    assert!(
        user[3]["text"]
            .as_str()
            .unwrap()
            .contains("notes.txt (text/plain, 11 bytes). Reason: unsupported type.")
    );
    assert_eq!(
        history[1],
        json!({"role":"assistant","content":[
        {"type":"text","text":"I'll look at the team."},
        {"type":"tool-call","toolCallId":"call-team","toolName":"get_team","input":{"slug":"forge"}}]})
    );
    assert_eq!(
        history[2]["content"][0]["output"],
        json!({"type":"json","value":{"name":"Forge"}})
    );
    let text = serde_json::to_string(&history).unwrap();
    assert!(
        !text.contains(":program:"),
        "program sub-calls are not model calls"
    );
    let tool = |id: &str| {
        history
            .iter()
            .filter(|m| m["role"] == "tool")
            .flat_map(|m| m["content"].as_array().unwrap())
            .find(|p| p["toolCallId"] == id)
            .unwrap()["output"]
            .clone()
    };
    assert_eq!(tool("call-risky")["type"], "execution-denied");
    assert_eq!(
        tool("call-question"),
        json!({"type":"json","value":{"answer":"b"}})
    );
    assert_eq!(
        tool("call-child"),
        json!({"type":"text","value":"Child summary."})
    );
    assert_eq!(
        tool("call-build"),
        json!({"type":"error-text","value":UNKNOWN_OUTCOME})
    );
    // The answer sits right after its question, before the composer reply.
    let question = history
        .iter()
        .position(|m| m["role"] == "tool" && m.to_string().contains("call-question"))
        .unwrap();
    assert_eq!(history[question + 1], json!({"role":"user","content":"B"}));
    // Delta-only text from the cancelled run survives as written.
    assert_eq!(
        history.last().unwrap(),
        &json!({"role":"assistant","content":[{"type":"text","text":"Partial answer"}]})
    );

    // Re-running is a no-op.
    let again = all(&importer, Command::Apply, &seed).await;
    assert_eq!(find(&again, thread.id).class, Class::AlreadyImported);
    assert_eq!(runtime_runs(&f, thread.id).await, 1);

    // The native client accepts the cursor and the model sees the history.
    let (events, _) = native_turn(&f, &seed, thread.id, "What did we decide?").await;
    assert!(
        events.iter().any(|e| e["type"] == "run.completed"),
        "{events:?}"
    );
    let prompts = f.script.model_prompts.lock().unwrap().clone();
    let prompt = serde_json::to_string(&prompts.last().unwrap().1).unwrap();
    for marker in [
        "Plan the marigold release",
        "Going with B.",
        "Child summary.",
        "What did we decide?",
    ] {
        assert!(prompt.contains(marker), "missing {marker}");
    }
    assert_eq!(runtime_runs(&f, thread.id).await, 2);

    let parity = all(&importer, Command::Parity, &seed).await;
    let report = find(&parity, thread.id);
    assert_eq!(
        (report.action, report.parity.as_deref()),
        ("verified-advanced", Some("ok"))
    );

    // Rollback after a native turn would hide that turn from EVE: refused by
    // default, explicit with --allow-diverged, and the native history is kept.
    let refused = all(
        &importer,
        Command::Rollback {
            allow_diverged: false,
        },
        &seed,
    )
    .await;
    assert_eq!(find(&refused, thread.id).action, "refused");
    let rolled = all(
        &importer,
        Command::Rollback {
            allow_diverged: true,
        },
        &seed,
    )
    .await;
    let report = find(&rolled, thread.id);
    assert_eq!(report.action, "rolled-back-diverged", "{:?}", report.reason);
    assert_eq!(report.reason.as_deref(), Some("runtime history retained"));
    assert_eq!(seed.cursor(thread.id).await, Some(eve_cursor));
    assert_eq!(
        seed.receipt(thread.id).await.as_deref(),
        Some("rolled-back")
    );
    assert_eq!(runtime_runs(&f, thread.id).await, 2);
    f.shutdown().await;
}

#[tokio::test]
async fn refuses_in_flight_threads_and_skips_threads_without_eve_history() {
    let pool = app().await;
    let f = Fixture::new(Mode::Finish, false).await;
    let seed = Seed::new(&pool).await;
    let importer = importer(&pool, &f, Some(Arc::new(Memory::default())));
    let mut expected = vec![];

    let running = seed.eve_thread().await;
    seed.run(&running, "running", "Still going", json!([]))
        .await;
    expected.push((running.id, Class::ActiveRun));

    let approval = seed.eve_thread().await;
    let run = seed
        .run(&approval, "waiting-for-approval", "Change it", json!([]))
        .await;
    seed.call(
        &approval,
        run,
        "call-1",
        "update_team",
        json!({"slug":"forge"}),
    )
    .await;
    sqlx::query("INSERT INTO agent_approvals(workspace_id,run_id,requested_for_user_id,capability_id,risk,input_hash,redacted_input_summary,nonce,expires_at) VALUES($1,$2,$3,'teams.update','reversible-write',$4,'{}',$5,clock_timestamp()+interval '1 hour')")
        .bind(&seed.workspace).bind(run).bind(&seed.user).bind("a".repeat(64)).bind(Uuid::new_v4().to_string()).execute(&pool).await.unwrap();
    expected.push((approval.id, Class::PendingInput));

    // An approved grant on an older run is still owned by that run.
    let older = seed.eve_thread().await;
    let first = seed.run(&older, "completed", "First", json!([])).await;
    sqlx::query("INSERT INTO agent_approvals(workspace_id,run_id,requested_for_user_id,capability_id,risk,input_hash,redacted_input_summary,state,nonce,expires_at) VALUES($1,$2,$3,'teams.update','reversible-write',$4,'{}','approved',$5,clock_timestamp()+interval '1 hour')")
        .bind(&seed.workspace).bind(first).bind(&seed.user).bind("b".repeat(64)).bind(Uuid::new_v4().to_string()).execute(&pool).await.unwrap();
    seed.run(&older, "completed", "Second", json!([])).await;
    expected.push((older.id, Class::PendingInput));

    let question = seed.eve_thread().await;
    let run = seed
        .run(&question, "waiting-for-approval", "Ask me", json!([]))
        .await;
    seed.call(
        &question,
        run,
        "call-q",
        "ask_question",
        json!({"prompt":"Why?"}),
    )
    .await;
    seed.eve(&question, run, json!({"type":"input.requested","data":{"requests":[{"requestId":Uuid::new_v4(),"kind":"question","prompt":"Why?","display":"text","action":{"callId":"call-q","kind":"tool-call","toolName":"ask_question","input":{"prompt":"Why?"}}}]}})).await;
    expected.push((question.id, Class::PendingInput));

    let fresh = seed.thread("eve", None).await;
    expected.push((fresh.id, Class::NoSession));
    let native = seed
        .thread("eve", Some(format!("native-v1.{}", Uuid::new_v4())))
        .await;
    expected.push((native.id, Class::Native));
    let codex = seed.thread("codex", Some("codex-session".into())).await;
    expected.push((codex.id, Class::NotEve));
    let invalid = seed.thread("eve", Some("not a cursor".into())).await;
    seed.run(&invalid, "completed", "Hello", json!([])).await;
    expected.push((invalid.id, Class::InvalidCursor));

    let looped = seed.eve_thread().await;
    let run = seed
        .run(&looped, "completed", "Loop occurrence", json!([]))
        .await;
    sqlx::query("UPDATE agent_runs SET requested_selection=requested_selection||jsonb_build_object('loopRunId',$2::text) WHERE id=$1")
        .bind(run).bind(Uuid::new_v4().to_string()).execute(&pool).await.unwrap();
    expected.push((looped.id, Class::Loop));

    let missing = seed.eve_thread().await;
    let run = Uuid::new_v4();
    sqlx::query("INSERT INTO agent_runs(id,thread_id,initiated_by_user_id,state,execution_kind,requested_selection,resolved_model_id) VALUES($1,$2,$3,'completed','forge-native','{\"provider\":\"openai\"}','fixture-model')")
        .bind(run).bind(missing.id).bind(&seed.user).execute(&pool).await.unwrap();
    expected.push((missing.id, Class::InvalidHistory));

    // A thread pinned by native hosted delivery is already native-owned.
    forge_store::agents::delivery::install(&pool).await.unwrap();
    let managed = seed.eve_thread().await;
    let run = seed
        .run(&managed, "completed", "Managed turn", json!([]))
        .await;
    sqlx::query("INSERT INTO forge_hosted.threads(thread_id,run_id,delivery_id,epoch,stage,deadline_ms) VALUES($1,$2,$3,1,'idle',0)")
        .bind(managed.id).bind(run).bind(Uuid::new_v4()).execute(&pool).await.unwrap();
    expected.push((managed.id, Class::Managed));

    let cursors: Vec<_> = {
        let mut all = vec![];
        for (id, _) in &expected {
            all.push(seed.cursor(*id).await);
        }
        all
    };
    let plan = all(&importer, Command::Plan, &seed).await;
    assert_eq!(plan.len(), expected.len());
    for (id, class) in &expected {
        let report = find(&plan, *id);
        assert_eq!(report.class, *class, "{report:?}");
        assert_eq!(
            report.action,
            if class.refused() {
                "refused"
            } else {
                "skipped"
            },
            "{report:?}"
        );
    }
    let applied = all(&importer, Command::Apply, &seed).await;
    for (index, (id, class)) in expected.iter().enumerate() {
        assert_eq!(find(&applied, *id).class, *class);
        assert_eq!(
            seed.cursor(*id).await,
            cursors[index],
            "thread {id} must be untouched"
        );
        assert_eq!(seed.receipt(*id).await, None);
        assert_eq!(runtime_runs(&f, *id).await, 0);
    }
    let summary = eve_import::summary(
        "plan",
        &[Batch {
            threads: plan,
            next: None,
        }],
    );
    assert_eq!(summary["classes"]["pending-input"], 3);
    assert_eq!(summary["actions"]["refused"], 6);
    f.shutdown().await;
}

#[tokio::test]
async fn resumes_after_crashes_and_serializes_concurrent_operators() {
    let pool = app().await;
    let f = Fixture::new(Mode::Finish, false).await;
    let seed = Seed::new(&pool).await;
    let blobs = Arc::new(Memory::default());
    let importer = importer(&pool, &f, Some(blobs.clone()));

    // Crash 1: the receipt was prepared but the runtime write never happened.
    let a = seed.eve_thread().await;
    let run = seed.run(&a, "completed", "Remember aster", json!([])).await;
    seed.say(&a, run, 0, "Aster noted.").await;
    sqlx::query("INSERT INTO forge_eve_import.threads(thread_id,workspace_id,user_id,eve_cursor,head_run_id,run_count,native_cursor,fingerprint,attempts,report,state,prepared_at) SELECT id,workspace_id,created_by_user_id,runtime_session_id,$2,1,'native-v1.stale',$3,ARRAY[$3],'{}','prepared',clock_timestamp() FROM agent_threads WHERE id=$1")
        .bind(a.id).bind(run).bind("0".repeat(64)).execute(&pool).await.unwrap();

    // Crash 2: the runtime holds a stale copy (an older head) from an attempt
    // that died before the cursor switch; the thread gained a turn since.
    let b = seed.eve_thread().await;
    let old = seed.run(&b, "completed", "Remember iris", json!([])).await;
    seed.say(&b, old, 0, "Iris noted.").await;
    let first = all(&importer, Command::Plan, &seed).await;
    assert_eq!(find(&first, b.id).class, Class::Importable);
    let stale = forge_agent_runtime::journal::ImportedConversation {
        conversation: b.id,
        run: old,
        workspace: seed.workspace.clone(),
        user: seed.user.clone(),
        provider: "openai".into(),
        model: "fixture-model".into(),
        history: vec![json!({"role":"user","content":"Remember iris"})],
        usage: (0, 0),
        fingerprint: "1".repeat(64),
        completed_at: Utc::now(),
    };
    f.store.import_conversation(&stale, &[]).await.unwrap();
    sqlx::query("INSERT INTO forge_eve_import.threads(thread_id,workspace_id,user_id,eve_cursor,head_run_id,run_count,native_cursor,fingerprint,attempts,report,state,prepared_at) SELECT id,workspace_id,created_by_user_id,runtime_session_id,$2,1,'native-v1.stale',$3,ARRAY[$3],'{}','prepared',clock_timestamp() FROM agent_threads WHERE id=$1")
        .bind(b.id).bind(old).bind("1".repeat(64)).execute(&pool).await.unwrap();
    let newer = seed.run(&b, "completed", "And lily", json!([])).await;
    seed.say(&b, newer, 0, "Lily noted.").await;

    // Without a receipt, an unknown runtime conversation is never overwritten.
    let c = seed.eve_thread().await;
    let run = seed.run(&c, "completed", "Remember tulip", json!([])).await;
    let foreign = forge_agent_runtime::journal::ImportedConversation {
        conversation: c.id,
        run: Uuid::new_v4(),
        ..stale
    };
    let foreign = forge_agent_runtime::journal::ImportedConversation {
        history: vec![json!({"role":"user","content":"Remember tulip"})],
        fingerprint: "foreign".into(),
        ..foreign
    };
    f.store.import_conversation(&foreign, &[]).await.unwrap();
    let _ = run;

    let plan = all(&importer, Command::Plan, &seed).await;
    assert_eq!(find(&plan, a.id).class, Class::Resumable);
    assert_eq!(find(&plan, b.id).class, Class::Resumable);

    // Two operators race over the same threads: each thread imports once.
    let other = importer.clone();
    let (left, right) = tokio::join!(
        all(&importer, Command::Apply, &seed),
        all(&other, Command::Apply, &seed)
    );
    for id in [a.id, b.id] {
        let actions = [find(&left, id).action, find(&right, id).action];
        assert_eq!(
            actions.iter().filter(|a| **a == "imported").count(),
            1,
            "{actions:?}"
        );
        assert!(
            actions
                .iter()
                .all(|a| ["imported", "busy", "skipped"].contains(a)),
            "{actions:?}"
        );
        assert_eq!(seed.receipt(id).await.as_deref(), Some("imported"));
        assert_eq!(runtime_runs(&f, id).await, 1);
    }
    assert!(
        [find(&left, c.id).action, find(&right, c.id).action]
            .iter()
            .all(|a| ["failed", "busy"].contains(a))
    );
    assert_eq!(seed.receipt(c.id).await.as_deref(), Some("prepared"));
    assert!(
        seed.cursor(c.id).await.unwrap().starts_with("eyJ"),
        "EVE cursor kept"
    );

    // The replaced copy names the newest head and has both turns.
    let head = Cursor::decode(&seed.cursor(b.id).await.unwrap())
        .unwrap()
        .run_id;
    assert_eq!(head, newer);
    let stored = f
        .store
        .imported_head(b.id, newer, &seed.workspace, &seed.user)
        .await
        .unwrap()
        .unwrap();
    let history = stored.state.unwrap().continuation_history();
    assert_eq!(history.len(), 4);
    let parity = all(&importer, Command::Parity, &seed).await;
    for id in [a.id, b.id] {
        assert_eq!(find(&parity, id).parity.as_deref(), Some("ok"));
    }
    f.shutdown().await;
}

#[tokio::test]
async fn rollback_restores_eve_and_reimport_replaces_the_runtime_copy() {
    let pool = app().await;
    let f = Fixture::new(Mode::Finish, false).await;
    let seed = Seed::new(&pool).await;
    let importer = importer(&pool, &f, None);
    let thread = seed.eve_thread().await;
    let eve_cursor = seed.cursor(thread.id).await;
    let run = seed
        .run(&thread, "completed", "Remember daisy", json!([]))
        .await;
    seed.say(&thread, run, 0, "Daisy noted.").await;
    assert_eq!(
        find(&all(&importer, Command::Apply, &seed).await, thread.id).action,
        "imported"
    );
    let native = seed.cursor(thread.id).await;

    // A run that starts on the native side blocks rollback until it ends.
    let active = Uuid::new_v4();
    sqlx::query("INSERT INTO agent_runs(id,thread_id,initiated_by_user_id,state,execution_kind,requested_selection) VALUES($1,$2,$3,'running','forge-native','{}')")
        .bind(active).bind(thread.id).bind(&seed.user).execute(&pool).await.unwrap();
    let blocked = all(
        &importer,
        Command::Rollback {
            allow_diverged: true,
        },
        &seed,
    )
    .await;
    assert_eq!(find(&blocked, thread.id).action, "refused");
    assert_eq!(find(&blocked, thread.id).class, Class::ActiveRun);
    // So does a native approval: EVE could never resolve it.
    sqlx::query("UPDATE agent_runs SET state='waiting-for-approval' WHERE id=$1")
        .bind(active)
        .execute(&pool)
        .await
        .unwrap();
    let waiting = all(
        &importer,
        Command::Rollback {
            allow_diverged: true,
        },
        &seed,
    )
    .await;
    assert_eq!(
        (
            find(&waiting, thread.id).action,
            find(&waiting, thread.id).class
        ),
        ("refused", Class::PendingInput)
    );
    assert_eq!(seed.cursor(thread.id).await, native);
    sqlx::query("DELETE FROM agent_runs WHERE id=$1")
        .bind(active)
        .execute(&pool)
        .await
        .unwrap();

    let rolled = all(
        &importer,
        Command::Rollback {
            allow_diverged: false,
        },
        &seed,
    )
    .await;
    let report = find(&rolled, thread.id);
    assert_eq!(
        (report.action, report.reason.as_deref()),
        ("rolled-back", None)
    );
    assert_eq!(seed.cursor(thread.id).await, eve_cursor);
    assert_eq!(
        runtime_runs(&f, thread.id).await,
        0,
        "unreferenced runtime copy removed"
    );
    let again = all(
        &importer,
        Command::Rollback {
            allow_diverged: false,
        },
        &seed,
    )
    .await;
    assert_eq!(find(&again, thread.id).action, "skipped");

    // Phase 1 continues on EVE, then the operator imports again.
    let later = seed.run(&thread, "completed", "And poppy", json!([])).await;
    seed.say(&thread, later, 0, "Poppy noted.").await;
    let plan = all(&importer, Command::Plan, &seed).await;
    assert_eq!(find(&plan, thread.id).class, Class::RolledBack);
    let applied = all(&importer, Command::Apply, &seed).await;
    let report = find(&applied, thread.id);
    assert_eq!(
        (report.action, report.parity.as_deref()),
        ("imported", Some("ok"))
    );
    assert_ne!(seed.cursor(thread.id).await, native);
    let (events, _) = native_turn(&f, &seed, thread.id, "Which flowers?").await;
    assert!(events.iter().any(|e| e["type"] == "run.completed"));
    let prompt =
        serde_json::to_string(&f.script.model_prompts.lock().unwrap().last().unwrap().1).unwrap();
    assert!(prompt.contains("Poppy noted.") && prompt.contains("Remember daisy"));
    f.shutdown().await;
}

#[tokio::test]
async fn parity_detects_runtime_tampering_and_cursor_drift() {
    let pool = app().await;
    let f = Fixture::new(Mode::Finish, false).await;
    let seed = Seed::new(&pool).await;
    let importer = importer(&pool, &f, None);
    let thread = seed.eve_thread().await;
    let run = seed
        .run(&thread, "completed", "Remember violet", json!([]))
        .await;
    seed.say(&thread, run, 0, "Violet noted.").await;
    assert_eq!(
        find(&all(&importer, Command::Apply, &seed).await, thread.id)
            .parity
            .as_deref(),
        Some("ok")
    );

    // Same fingerprint, edited history: parity must not trust the receipt.
    sqlx::query("UPDATE forge_runtime.sessions SET engine_state=jsonb_set(engine_state,'{messages,2,content,0,text}','\"Rose noted.\"') WHERE run_id=$1")
        .bind(run).execute(f.store.pool()).await.unwrap();
    let parity = all(&importer, Command::Parity, &seed).await;
    let report = find(&parity, thread.id);
    assert_eq!(report.action, "mismatch");
    assert!(
        report
            .parity
            .as_deref()
            .unwrap()
            .starts_with("assistant text 0 differs"),
        "{report:?}"
    );

    sqlx::query("UPDATE forge_runtime.sessions SET engine_state=jsonb_set(engine_state,'{messages,2,content,0,text}','\"Violet noted.\"') WHERE run_id=$1")
        .bind(run).execute(f.store.pool()).await.unwrap();
    assert_eq!(
        find(&all(&importer, Command::Parity, &seed).await, thread.id)
            .parity
            .as_deref(),
        Some("ok")
    );

    // A cursor changed outside the tool, without a native turn.
    sqlx::query("UPDATE agent_threads SET runtime_session_id=$2 WHERE id=$1")
        .bind(thread.id)
        .bind(format!("native-v1.{}", Uuid::new_v4()))
        .execute(&pool)
        .await
        .unwrap();
    let parity = all(&importer, Command::Parity, &seed).await;
    assert_eq!(find(&parity, thread.id).action, "mismatch");
    let plan = all(&importer, Command::Plan, &seed).await;
    assert_eq!(find(&plan, thread.id).class, Class::Diverged);
    f.shutdown().await;
}

#[tokio::test]
async fn very_long_histories_are_bounded_and_compact_on_the_next_native_turn() {
    let pool = app().await;
    let f = Fixture::new(Mode::Finish, false).await;
    let seed = Seed::new(&pool).await;
    let importer = importer(&pool, &f, None);
    let thread = seed.eve_thread().await;
    let filler = "lorem ipsum ".repeat(300);
    for turn in 0..300 {
        let run = seed
            .run(
                &thread,
                "completed",
                &format!("Turn {turn}: {filler}"),
                json!([]),
            )
            .await;
        let id = format!("call-{turn}");
        seed.call(
            &thread,
            run,
            &id,
            "get_team",
            json!({"slug":format!("team-{turn}")}),
        )
        .await;
        seed.result(
            &thread,
            run,
            &id,
            "get_team",
            "completed",
            json!({"type":"text","value":filler}),
        )
        .await;
        seed.say(&thread, run, 1, &format!("Answer {turn}")).await;
    }
    let applied = all(&importer, Command::Apply, &seed).await;
    let report = find(&applied, thread.id);
    assert_eq!(
        (report.action, report.parity.as_deref()),
        ("imported", Some("ok")),
        "{report:?}"
    );
    let stats = report.stats.as_ref().unwrap();
    assert_eq!(stats.turns, 300);
    assert!(
        stats.omitted_turns > 200 && stats.omitted_turns < 300,
        "{stats:?}"
    );
    assert!(stats.text_bytes <= history::TEXT_BUDGET);
    let head = Cursor::decode(&seed.cursor(thread.id).await.unwrap())
        .unwrap()
        .run_id;
    let stored = f
        .store
        .imported_head(thread.id, head, &seed.workspace, &seed.user)
        .await
        .unwrap()
        .unwrap();
    let history = stored.state.unwrap().continuation_history();
    assert_eq!(history[0]["content"][0]["text"], OMITTED_MARKER);
    assert!(history.last().unwrap().to_string().contains("Answer 299"));

    // EVE's own compaction summaries are private; the native engine compacts
    // the imported transcript itself before its first model answer.
    let before = f.script.model_prompts.lock().unwrap().len();
    let (events, _) = native_turn(&f, &seed, thread.id, "Summarize everything").await;
    assert!(
        events.iter().any(|e| e["type"] == "run.completed"),
        "{events:?}"
    );
    let prompts = f.script.model_prompts.lock().unwrap()[before..].to_vec();
    assert!(
        prompts.len() >= 2,
        "expected a compaction request before the answer"
    );
    let last = serde_json::to_string(&prompts.last().unwrap().1).unwrap();
    assert!(
        !last.contains("Turn 250:"),
        "the answer runs on the compacted context"
    );
    f.shutdown().await;
}

/// Every valid EVE event in the exported reference corpus, as the application
/// would store it, materializes without panicking into a valid native request.
#[test]
fn reference_eve_event_corpus_materializes_or_is_rejected_explicitly() {
    let fixtures: Value =
        serde_json::from_str(include_str!("../../../reference-fixtures.json")).unwrap();
    let thread = ThreadRow {
        id: Uuid::new_v4(),
        workspace_id: "corpus-workspace".into(),
        created_by_user_id: "corpus-user".into(),
        runtime_kind: "eve".into(),
        runtime_session_id: Some("corpus".into()),
    };
    let run = RunRow {
        id: Uuid::new_v4(),
        state: "completed".into(),
        provider: Some("openai".into()),
        resolved_model_id: Some("fixture-model".into()),
        input_tokens: 0,
        output_tokens: 0,
        completed_at: Some(Utc::now()),
        updated_at: Utc::now(),
    };
    let mut accepted = 0;
    let mut rejected = HashMap::new();
    let cases = fixtures["eve"]["events"].as_array().unwrap();
    for case in cases.iter().filter(|c| c["valid"] == true) {
        let mut events = vec![EventRow {
            run_id: run.id,
            source: "forge".into(),
            kind: "run.created".into(),
            payload: json!({"message":"Corpus turn","attachments":[]}),
        }];
        events.extend(case["events"].as_array().unwrap().iter().map(|e| EventRow {
            run_id: run.id,
            source: "eve".into(),
            kind: e["type"].as_str().unwrap().into(),
            payload: e["payload"].clone(),
        }));
        let ledger = Ledger {
            thread: thread.clone(),
            runs: vec![run.clone()],
            events,
            attachments: vec![],
            open_approvals: 0,
            loop_owned: false,
            hosted_pinned: false,
            receipt: None,
        };
        match history::materialize(&ledger, &Default::default()) {
            Ok(materialized) => {
                forge_agent_runtime::engine::State::imported(
                    forge_agent_runtime::engine::ImportBinding {
                        user: "corpus-user",
                        workspace: "corpus-workspace",
                        run: &run.id.to_string(),
                        provider: "openai",
                        model: "fixture-model",
                    },
                    materialized.history,
                    (0, 0),
                )
                .unwrap_or_else(|_| panic!("native request rejected {case}"));
                accepted += 1;
            }
            Err(error) => *rejected.entry(error.0).or_insert(0) += 1,
        }
    }
    // Only histories the providers cannot accept are refused, explicitly:
    // tool names outside [A-Za-z0-9_-], or a result naming no known call.
    assert!(accepted > 100, "{accepted}");
    assert!(
        rejected.keys().all(|k| [
            "tool-name",
            "tool-call-without-id",
            "tool-result-without-call"
        ]
        .contains(k)),
        "{rejected:?}"
    );
}

#[tokio::test]
async fn operator_command_needs_explicit_databases_and_confirmed_writes() {
    let pool = app().await;
    let f = Fixture::new(Mode::Finish, false).await;
    let seed = Seed::new(&pool).await;
    let thread = seed.eve_thread().await;
    let run = seed
        .run(&thread, "completed", "Remember lotus", json!([]))
        .await;
    seed.say(&thread, run, 0, "Lotus noted.").await;
    let app_url = std::env::var("FORGE_RUST_EVE_IMPORT_TEST_DATABASE_URL").unwrap();
    let runtime_url = std::env::var("FORGE_RUST_RUNTIME_TEST_DATABASE_URL").unwrap();
    let command = |args: &[&str], environment: &str| {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_forge-hosted"));
        command
            .env_clear()
            .env("DATABASE_URL", &app_url)
            .env("FORGE_ENVIRONMENT", environment)
            .env("FORGE_RUST_RUNTIME_DATABASE_URL", &runtime_url)
            .arg("eve-import")
            .args(args);
        command.output().unwrap()
    };
    let lines = |output: &std::process::Output| -> Vec<Value> {
        String::from_utf8(output.stdout.clone())
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    };
    let missing = std::process::Command::new(env!("CARGO_BIN_EXE_forge-hosted"))
        .env_clear()
        .args(["eve-import", "plan"])
        .output()
        .unwrap();
    assert!(!missing.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&missing.stderr).unwrap(),
        json!({"code":"INVALID_CONFIGURATION"})
    );

    let plan = command(&["plan", "--workspace", &seed.workspace], "development");
    assert!(
        plan.status.success(),
        "{}",
        String::from_utf8_lossy(&plan.stderr)
    );
    let output = lines(&plan);
    assert_eq!(output[0]["class"], "importable");
    assert_eq!(output[0]["action"], "would-import");
    assert_eq!(output.last().unwrap()["summary"], true);
    assert_eq!(output.last().unwrap()["classes"]["importable"], 1);

    let unconfirmed = command(
        &[
            "apply",
            "--workspace",
            &seed.workspace,
            "--without-attachment-bytes",
        ],
        "staging",
    );
    assert!(!unconfirmed.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&unconfirmed.stderr).unwrap(),
        json!({"code":"ENVIRONMENT_NOT_CONFIRMED"})
    );
    // Development defaults to local files; a deployed adapter without
    // credentials must stop the import before any thread is touched.
    let no_storage = std::process::Command::new(env!("CARGO_BIN_EXE_forge-hosted"))
        .env_clear()
        .env("DATABASE_URL", &app_url)
        .env("FORGE_ENVIRONMENT", "development")
        .env("FORGE_RUST_RUNTIME_DATABASE_URL", &runtime_url)
        .env("FORGE_AGENT_BLOB_ADAPTER", "vercel-private")
        .args(["eve-import", "apply", "--workspace", &seed.workspace])
        .output()
        .unwrap();
    assert!(!no_storage.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&no_storage.stderr).unwrap(),
        json!({"code":"ATTACHMENT_STORAGE_UNAVAILABLE"})
    );

    let apply = command(
        &[
            "apply",
            "--workspace",
            &seed.workspace,
            "--without-attachment-bytes",
            "--batch-size",
            "1",
        ],
        "development",
    );
    assert!(
        apply.status.success(),
        "{}",
        String::from_utf8_lossy(&apply.stderr)
    );
    let output = lines(&apply);
    assert_eq!(
        (output[0]["action"].clone(), output[0]["parity"].clone()),
        (json!("imported"), json!("ok"))
    );
    let parity = command(&["parity", "--workspace", &seed.workspace], "development");
    assert!(parity.status.success());
    assert_eq!(lines(&parity).last().unwrap()["actions"]["verified"], 1);
    let rollback = command(
        &["rollback", "--thread", &thread.id.to_string()],
        "development",
    );
    assert!(rollback.status.success());
    assert_eq!(lines(&rollback)[0]["action"], "rolled-back");
    assert!(
        !seed
            .cursor(thread.id)
            .await
            .unwrap()
            .starts_with("native-v1.")
    );
    f.shutdown().await;
}
