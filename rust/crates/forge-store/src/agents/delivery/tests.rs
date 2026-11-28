use super::*;
use crate::{
    Database,
    agents::{
        approval_service::{Decision, Request, Service},
        *,
    },
};
use chrono::{Duration, Utc};
use forge_core::{
    actor::{Actor, Authentication},
    agents::runtime::{
        ConversationFence, DeliveryPhase, DeliverySnapshot, HandoffAuthority, IntentState,
    },
};
use serde_json::json;
use sqlx::postgres::PgConnectOptions;

struct Fixture {
    db: Database,
    actor: Actor,
    thread: Thread,
}
impl Fixture {
    async fn new() -> Self {
        let options: PgConnectOptions = std::env::var("FORGE_RUST_TEST_DATABASE_URL")
            .expect("Run scripts/test-rust-postgres.py")
            .parse()
            .unwrap();
        assert_eq!(options.get_host(), "127.0.0.1");
        assert_eq!(options.get_username(), "forge_rust_test");
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await
            .unwrap();
        install(&pool).await.unwrap();
        verify(&pool).await.unwrap();
        let db = Database::new(pool);
        let actor = Actor {
            user_id: Uuid::new_v4().to_string(),
            workspace_id: Uuid::new_v4().to_string(),
            workspace_role: "owner".into(),
            authentication: Authentication::Session {
                session_id: Uuid::new_v4().to_string(),
            },
            scopes: None,
            loop_scope: None,
        };
        let mut tx = db.begin().await.unwrap();
        sqlx::query(r#"INSERT INTO "user"(id,name,email,email_verified) VALUES($1,'Ledger tester',$2,true)"#)
        .bind(&actor.user_id)
        .bind(format!("{}@example.test",actor.user_id))
        .execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO organization(id,name,slug) VALUES($1,'Ledger test',$1)")
            .bind(&actor.workspace_id)
            .execute(&mut *tx)
            .await
            .unwrap();
        let thread = threads::create_in(
            &mut tx,
            &CreateThread {
                id: Uuid::new_v4(),
                workspace_id: actor.workspace_id.clone(),
                created_by_user_id: actor.user_id.clone(),
                title: "Delivery".into(),
                status: ThreadStatus::Active,
                runtime_kind: Runtime::Eve,
                runtime_session_id: None,
                created_at: Utc::now(),
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        Self { db, actor, thread }
    }
    async fn run(&self, tx: &mut Tx) -> Run {
        let run_id:Uuid=sqlx::query_scalar(r#"
        INSERT INTO agent_runs(thread_id,initiated_by_user_id,state,execution_kind,requested_selection)
        VALUES($1,$2,'running','forge-native','{}')
        RETURNING id
    "#)
            .bind(self.thread.id).bind(&self.actor.user_id).fetch_one(&mut **tx).await.unwrap();
        sqlx::query(
            r#"
            INSERT INTO
            agent_events(thread_id,run_id,source,source_event_id,sequence,type,payload_json,occurred_at)
            VALUES($1,$2,'forge','created',1,'run.created','{}',now())
            "#,
        )
        .bind(self.thread.id)
        .bind(run_id)
        .execute(&mut **tx)
        .await
        .unwrap();
        runs::get_in(tx, &self.actor.workspace_id, run_id)
            .await
            .unwrap()
            .unwrap()
    }
    async fn request(&self, tx: &mut Tx, run: Uuid) -> (Uuid, Uuid) {
        let request_id = Uuid::new_v4();
        let input = Request {
            approval_id: None,
            run_id: run,
            capability_id: "teams.update".into(),
            capability_version: "1".into(),
            risk: Risk::ReversibleWrite,
            input: json!({"team":"test"}),
            redacted_input_summary: json!({"summary":"Update team","details":{"runtimeRequestId":request_id}}),
            expires_at: Some(Utc::now() + Duration::hours(1)),
        };
        let result = Service::new(self.db.clone())
            .request_in(tx, &self.actor, &input)
            .await
            .unwrap();
        (result.approval.id, request_id)
    }
    async fn resolve(&self, tx: &mut Tx, id: Uuid, request: Uuid) -> Input {
        let resolved = Service::new(self.db.clone())
            .resolve_queued_in(tx, &self.actor, id, Decision::Approved, true)
            .await
            .unwrap();
        accept(
            tx,
            self.thread.id,
            resolved.approval.run_id,
            id,
            request,
            true,
            resolved.event.sequence,
        )
        .await
        .unwrap()
    }
}

fn payload() -> StartPayload {
    StartPayload {
        message: "Read the test attachment".into(),
        attachments: vec![
            json!({"name":"fixture.txt","contentType":"text/plain","contentBase64":"dGVzdA=="}),
        ],
    }
}
fn admission(lease: &Lease) -> DeliveryReceipt {
    DeliveryReceipt {
        run_id: lease.run_id,
        input_generation: 0,
        stream_start_index: 0,
        current_delivery: true,
        replayed: false,
        handoff_id: None,
    }
}
fn boundary(lease: &Lease) -> DrainBoundary {
    let delivery = DeliverySnapshot {
        run_id: lease.run_id,
        input_generation: 0,
        state_revision: 3,
        next_index: 2,
        phase: DeliveryPhase::Waiting,
        cancelled: false,
        delivery_only: false,
    };
    DrainBoundary {
        conversation: ConversationFence {
            conversation_id: lease.thread_id,
            head_run_id: lease.run_id,
            generation: 0,
        },
        execution: delivery.clone(),
        delivery,
    }
}
fn queued(input: &Input, thread: Uuid, sequence: u64) -> IntentReceipt {
    IntentReceipt {
        intent_id: input.id,
        sequence,
        original_run_id: input.run_id,
        request_id: input.request_id,
        approved: input.approved,
        state: IntentState::Queued,
        handoff_id: None,
        activation_run_id: None,
        stream_start_index: None,
        replayed: false,
        conversation: ConversationFence {
            conversation_id: thread,
            head_run_id: input.run_id,
            generation: 0,
        },
    }
}
async fn ending(tx: &mut Tx, thread: Uuid, id: Uuid) -> (Option<i32>, bool) {
    let saved = subscription(tx, thread, id).await.unwrap().unwrap();
    (saved.final_sequence, saved.acknowledged)
}
#[tokio::test]
async fn stale_owner_cannot_advance_or_release_and_certified_subscriptions_stay_closed() {
    let f = Fixture::new().await;
    let thread = f.thread.id;
    let mut tx = f.db.begin().await.unwrap();
    let run = f.run(&mut tx).await;
    start(&mut tx, &f.thread, &run, payload(), 42, 1)
        .await
        .unwrap();
    let lease = claim(&mut tx, thread, 60_000).await.unwrap().unwrap();
    assert!(claim(&mut tx, thread, 60_000).await.unwrap().is_none());
    let current = guard(&mut tx, &lease).await.unwrap();
    assert_eq!(
        current.start.unwrap().attachments[0]["contentBase64"],
        "dGVzdA=="
    );
    let end = boundary(&lease);
    assert!(park(&mut tx, &lease, &end, "p").await.is_err());
    tx.commit().await.unwrap();

    let mut tx = f.db.begin().await.unwrap();
    sqlx::query(
        "UPDATE forge_hosted.threads SET lease_until=now()-interval '1 second' WHERE thread_id=$1",
    )
    .bind(thread)
    .execute(&mut *tx)
    .await
    .unwrap();
    let takeover = claim(&mut tx, thread, 60_000).await.unwrap().unwrap();
    assert_ne!(takeover.token, lease.token);
    assert!(admit(&mut tx, &lease, &admission(&lease)).await.is_err());
    release(&mut tx, &lease).await.unwrap();
    renew(&mut tx, &takeover, 60_000).await.unwrap();
    admit(&mut tx, &takeover, &admission(&takeover))
        .await
        .unwrap();
    assert!(
        load(&mut tx, thread)
            .await
            .unwrap()
            .unwrap()
            .start
            .is_none()
    );
    draining(&mut tx, &takeover).await.unwrap();
    let mut wrong = end.clone();
    wrong.delivery.input_generation += 1;
    assert!(
        park(&mut tx, &takeover, &wrong, "position-2")
            .await
            .is_err()
    );
    park(&mut tx, &takeover, &end, "position-2").await.unwrap();
    assert_eq!(ending(&mut tx, thread, run.id).await, (Some(1), false));
    let second = f.run(&mut tx).await;
    assert!(
        start(&mut tx, &f.thread, &second, payload(), 50, 1)
            .await
            .is_err()
    );
    assert!(ack(&mut tx, &takeover, &wrong).await.is_err());
    ack(&mut tx, &takeover, &end).await.unwrap();
    assert_eq!(ending(&mut tx, thread, run.id).await, (Some(1), true));
    ack(&mut tx, &takeover, &end).await.unwrap();
    release(&mut tx, &takeover).await.unwrap();
    assert!(claim(&mut tx, thread, 60_000).await.unwrap().is_none());
    request_cancel(&mut tx, thread, run.id).await.unwrap();
    assert!(
        start(&mut tx, &f.thread, &second, payload(), 50, 1)
            .await
            .is_err()
    );
    let recancel = claim(&mut tx, thread, 60_000).await.unwrap().unwrap();
    redrain(&mut tx, &recancel).await.unwrap();
    assert_eq!(ending(&mut tx, thread, run.id).await, (Some(1), true));
    assert_eq!(
        guard(&mut tx, &recancel)
            .await
            .unwrap()
            .admission
            .unwrap()
            .stream_start_index,
        2
    );
    record_cancelled(&mut tx, &recancel, run.id).await.unwrap();
    request_cancel(&mut tx, thread, run.id).await.unwrap();
    assert!(
        pending_cancellations(&mut tx, thread)
            .await
            .unwrap()
            .is_empty()
    );
    let mut updated = end.clone();
    updated.delivery.next_index = 3;
    park(&mut tx, &recancel, &updated, "position-3")
        .await
        .unwrap();
    assert_eq!(ending(&mut tx, thread, run.id).await, (Some(1), true));
    ack(&mut tx, &recancel, &updated).await.unwrap();
    start(&mut tx, &f.thread, &second, payload(), 50, 1)
        .await
        .unwrap();
    let second_lease = claim(&mut tx, thread, 60_000).await.unwrap().unwrap();
    request_cancel(&mut tx, thread, second.id).await.unwrap();
    cancel_unadmitted(&mut tx, &second_lease).await.unwrap();
    assert_eq!(ending(&mut tx, thread, second.id).await, (Some(1), true));
    let restored = load(&mut tx, thread).await.unwrap().unwrap();
    assert_eq!((restored.run_id, restored.delivery_id), (run.id, run.id));
    assert_eq!(restored.deadline_ms, 42);
    assert_eq!(restored.final_cursor.as_deref(), Some("position-3"));
    assert_eq!(restored.boundary.as_ref(), Some(&updated));
    assert!(claim(&mut tx, thread, 60_000).await.unwrap().is_none());
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn queued_decisions_roll_back_together_and_ambiguous_handoffs_require_positive_receipts() {
    let f = Fixture::new().await;
    let thread = f.thread.id;
    let mut tx = f.db.begin().await.unwrap();
    let origin = f.run(&mut tx).await;
    start(&mut tx, &f.thread, &origin, payload(), 700, 1)
        .await
        .unwrap();
    let a = claim(&mut tx, thread, 60_000).await.unwrap().unwrap();
    admit(&mut tx, &a, &admission(&a)).await.unwrap();
    let first = f.request(&mut tx, origin.id).await;
    let second = f.request(&mut tx, origin.id).await;
    let end_a = boundary(&a);
    park(&mut tx, &a, &end_a, "A").await.unwrap();
    ack(&mut tx, &a, &end_a).await.unwrap();
    let active = f.run(&mut tx).await;
    start(&mut tx, &f.thread, &active, payload(), 800, 1)
        .await
        .unwrap();
    let b = claim(&mut tx, thread, 60_000).await.unwrap().unwrap();
    admit(&mut tx, &b, &admission(&b)).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = f.db.begin().await.unwrap();
    f.resolve(&mut tx, first.0, first.1).await;
    tx.rollback().await.unwrap();
    let mut tx = f.db.begin().await.unwrap();
    assert!(pending(&mut tx, thread).await.unwrap().is_empty());
    assert_eq!(
        approvals::get(&mut tx, first.0)
            .await
            .unwrap()
            .unwrap()
            .state,
        ApprovalState::Pending
    );
    let first = f.resolve(&mut tx, first.0, first.1).await;
    let second = f.resolve(&mut tx, second.0, second.1).await;
    let origin_state: RunState = sqlx::query_scalar("SELECT state FROM agent_runs WHERE id=$1")
        .bind(origin.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(origin_state, RunState::WaitingForApproval);
    let active_snapshot = guard(&mut tx, &b).await.unwrap();
    assert_eq!(
        (active_snapshot.run_id, active_snapshot.stage),
        (active.id, Stage::Active)
    );
    let first_sub = subscription(&mut tx, thread, first.id)
        .await
        .unwrap()
        .unwrap();
    assert!(first_sub.final_sequence.is_none());
    assert_eq!(
        accept(
            &mut tx,
            thread,
            origin.id,
            first.id,
            first.request_id,
            true,
            first_sub.first_sequence
        )
        .await
        .unwrap()
        .id,
        first.id
    );
    assert!(
        accept(
            &mut tx,
            thread,
            origin.id,
            first.id,
            first.request_id,
            false,
            first_sub.first_sequence
        )
        .await
        .is_err()
    );
    let first_receipt = queued(&first, thread, 1);
    let second_receipt = queued(&second, thread, 2);
    assert!(record_enqueue(&mut tx, &b, &second_receipt).await.is_err());
    record_enqueue(&mut tx, &b, &first_receipt).await.unwrap();
    record_enqueue(&mut tx, &b, &second_receipt).await.unwrap();
    let end_b = boundary(&b);
    park(&mut tx, &b, &end_b, "B").await.unwrap();
    ack(&mut tx, &b, &end_b).await.unwrap();
    let mut plan = HandoffPlan {
        id: Uuid::new_v4(),
        conversation: end_b.conversation.clone(),
        anchor_intent_id: second.id,
        intent_ids: vec![second.id],
        prefix_end_sequence: 2,
        activation_run_id: origin.id,
        authority: HandoffAuthority {
            provider: "anthropic".into(),
            model_id: "fixture".into(),
            reasoning_effort: "medium".into(),
        },
        boundary: end_b.clone(),
    };
    assert!(
        activate(&mut tx, &b, &plan, RunState::WaitingForApproval, None)
            .await
            .is_err()
    );
    plan.anchor_intent_id = first.id;
    plan.intent_ids = vec![first.id, second.id];
    let c = activate(&mut tx, &b, &plan, RunState::WaitingForApproval, None)
        .await
        .unwrap();
    assert_ne!(c.epoch, b.epoch);
    assert_eq!(guard(&mut tx, &c).await.unwrap().deadline_ms, 700);
    assert!(guard(&mut tx, &b).await.is_err());
    assert!(invalidate(&mut tx, &c).await.is_err());
    let mut prepared = first_receipt.clone();
    prepared.state = IntentState::Prepared;
    prepared.handoff_id = Some(plan.id);
    record_enqueue(&mut tx, &c, &prepared).await.unwrap();
    assert!(invalidate(&mut tx, &c).await.is_err());
    // Only a post-plan probe confirming disassociation permits rollback. A
    // native expiry also settles its own subscriber while keeping other inputs.
    let mut expired = second_receipt;
    expired.state = IntentState::Expired;
    record_enqueue(&mut tx, &c, &expired).await.unwrap();
    let restored = invalidate(&mut tx, &c).await.unwrap();
    let state = guard(&mut tx, &restored).await.unwrap();
    assert_eq!(
        (state.run_id, state.stage, state.deadline_ms),
        (active.id, Stage::Idle, 800)
    );
    assert_eq!(state.final_cursor.as_deref(), Some("B"));
    let rest = pending(&mut tx, thread).await.unwrap();
    assert_eq!(rest.len(), 1);
    assert_eq!(rest[0].id, first.id);
    assert_eq!(ending(&mut tx, thread, first.id).await, (None, false));
    let expired_end = ending(&mut tx, thread, second.id).await;
    assert!(expired_end.0.is_some() && expired_end.1);
    record_enqueue(&mut tx, &restored, &expired).await.unwrap();
    assert_eq!(ending(&mut tx, thread, second.id).await, expired_end);

    // A fresh plan now includes a second origin. Each input gets its own run's
    // public high-water mark at Parked and becomes closeable together on ACK.
    let third_request = f.request(&mut tx, active.id).await;
    let third = f.resolve(&mut tx, third_request.0, third_request.1).await;
    record_enqueue(&mut tx, &restored, &first_receipt)
        .await
        .unwrap();
    record_enqueue(&mut tx, &restored, &queued(&third, thread, 3))
        .await
        .unwrap();
    plan.id = Uuid::new_v4();
    plan.intent_ids = vec![first.id, third.id];
    plan.prefix_end_sequence = 3;
    plan.activation_run_id = active.id;
    let activated = activate(
        &mut tx,
        &restored,
        &plan,
        RunState::WaitingForApproval,
        None,
    )
    .await
    .unwrap();
    let receipt = DeliveryReceipt {
        handoff_id: Some(plan.id),
        input_generation: 1,
        ..admission(&activated)
    };
    admit(&mut tx, &activated, &receipt).await.unwrap();
    let mut end = boundary(&activated);
    end.delivery.input_generation = 1;
    end.execution.input_generation = 1;
    end.conversation.generation = 1;
    park(&mut tx, &activated, &end, "C").await.unwrap();
    let third_sequence = subscription(&mut tx, thread, third.id)
        .await
        .unwrap()
        .unwrap()
        .first_sequence;
    assert_eq!(
        ending(&mut tx, thread, first.id).await,
        (expired_end.0, false)
    );
    assert_eq!(
        ending(&mut tx, thread, third.id).await,
        (Some(third_sequence), false)
    );
    assert_eq!(ending(&mut tx, thread, second.id).await, expired_end);
    ack(&mut tx, &activated, &end).await.unwrap();
    ack(&mut tx, &activated, &end).await.unwrap();
    assert_eq!(
        ending(&mut tx, thread, first.id).await,
        (expired_end.0, true)
    );
    assert_eq!(
        ending(&mut tx, thread, third.id).await,
        (Some(third_sequence), true)
    );
    sqlx::query("DELETE FROM agent_threads WHERE id=$1")
        .bind(thread)
        .execute(&mut *tx)
        .await
        .unwrap();
    assert!(!pinned(&mut tx, thread).await.unwrap());
    assert!(
        subscription(&mut tx, thread, first.id)
            .await
            .unwrap()
            .is_none()
    );
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn abandoned_start_content_expires_while_its_identity_remains_recoverable() {
    let f = Fixture::new().await;
    let deadline = -2_000_000_000_000_i64;
    let mut tx = f.db.begin().await.unwrap();
    let run = f.run(&mut tx).await;
    start(&mut tx, &f.thread, &run, payload(), deadline, 1)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        redact_expired_starts(&f.db, deadline - 1, 1).await.unwrap(),
        0
    );
    assert_eq!(redact_expired_starts(&f.db, deadline, 1).await.unwrap(), 1);
    let mut tx = f.db.begin().await.unwrap();
    let lease = claim(&mut tx, f.thread.id, 60_000).await.unwrap().unwrap();
    let current = guard(&mut tx, &lease).await.unwrap();
    assert!(current.start.is_none());
    assert_eq!(current.stage, Stage::Starting);
    assert_eq!(current.run_id, run.id);
    assert!(
        subscription(&mut tx, f.thread.id, run.id)
            .await
            .unwrap()
            .unwrap()
            .final_sequence
            .is_none()
    );
    admit(&mut tx, &lease, &admission(&lease)).await.unwrap();
    tx.commit().await.unwrap();
}
