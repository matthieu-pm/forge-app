//! Application-side ownership of native input deliveries. Network work belongs
//! to the supervisor. This module commits application state and its receipt in
//! the same transaction under a checked actor and delivery lease.
use super::super::local::forge_event;
use super::*;
use async_trait::async_trait;
use delivery::{Lease, Stage};
use forge_core::agents::runtime::{DeliveryPhase, DrainBoundary, HandoffPlan};
use std::{
    collections::{HashSet, VecDeque},
    time::Duration,
};

#[derive(Clone, Copy)]
pub enum RecoveryTarget {
    Thread(Uuid),
    Run(Uuid),
}

fn checked_continuation(
    runtime: &dyn AgentRuntime,
    thread: &Thread,
    current: &delivery::Current,
) -> Result<Option<runtime::Continuation>, StoreError> {
    if thread.runtime_kind == Runtime::Eve && thread.runtime_session_id != current.final_cursor {
        return Err(StoreError::Conflict);
    }
    match (&current.boundary, &current.final_cursor) {
        (None, None) => Ok(None),
        (Some(boundary), Some(cursor)) => {
            let proof = runtime
                .input_continuation(cursor)
                .ok_or(StoreError::Conflict)?;
            if current.thread_id != thread.id
                || boundary.conversation.conversation_id != thread.id
                || runtime
                    .cursor_run_id(cursor)
                    .and_then(|id| Uuid::parse_str(&id).ok())
                    != Some(boundary.delivery.run_id)
                || proof.head_run_id != boundary.conversation.head_run_id.to_string()
                || proof.owner_run_id != boundary.execution.run_id.to_string()
            {
                return Err(StoreError::Conflict);
            }
            Ok(Some(proof))
        }
        _ => Err(StoreError::Conflict),
    }
}

impl Service {
    pub(super) async fn managed_start_mode(
        &self,
        tx: &mut JournalTransaction,
        thread: &Thread,
        runtime: &dyn AgentRuntime,
    ) -> Result<bool, StoreError> {
        if delivery::pinned(tx, thread.id).await? {
            if !runtime.supports_delivery_queue() {
                return Err(unavailable());
            }
            let current = delivery::load(tx, thread.id)
                .await?
                .ok_or(StoreError::Conflict)?;
            if current.stage != Stage::Idle
                || !delivery::pending(tx, thread.id).await?.is_empty()
                || !delivery::pending_cancellations(tx, thread.id)
                    .await?
                    .is_empty()
            {
                return Err(StoreError::Conflict);
            }
            checked_continuation(runtime, thread, &current)?;
            // A local desktop turn can share this app thread. Its checkpoint
            // is independent from the last successfully drained native cursor.
            if thread.runtime_kind != Runtime::Eve {
                let local_busy: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM agent_runs WHERE thread_id=$1 AND execution_kind='external-agent' AND state IN ('created','connecting','running','waiting-for-approval','reconnecting'))"
                ).bind(thread.id).fetch_one(&mut **tx).await?;
                if local_busy {
                    return Err(StoreError::Conflict);
                }
            }
            return Ok(true);
        }
        if !runtime.supports_delivery_queue() || thread.runtime_session_id.is_some() {
            return Ok(false);
        }
        let previous: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM agent_runs WHERE thread_id=$1)")
                .bind(thread.id)
                .fetch_one(&mut **tx)
                .await?;
        Ok(!previous)
    }

    pub(in crate::agents::coordinator) async fn allow_local_switch(
        &self,
        tx: &mut JournalTransaction,
        thread: &Thread,
    ) -> Result<(), StoreError> {
        if !delivery::pinned(tx, thread.id).await? {
            return Ok(());
        }
        let current = delivery::load(tx, thread.id)
            .await?
            .ok_or(StoreError::Conflict)?;
        if current.stage != Stage::Idle
            || !delivery::pending(tx, thread.id).await?.is_empty()
            || !delivery::pending_cancellations(tx, thread.id)
                .await?
                .is_empty()
        {
            return Err(StoreError::Conflict);
        }
        if thread.runtime_kind == Runtime::Eve {
            let runtime = self.runtime(Runtime::Eve)?;
            if !runtime.supports_delivery_queue()
                || checked_continuation(runtime.as_ref(), thread, &current)?
                    .is_some_and(|p| p.pending_inputs)
            {
                return Err(StoreError::Conflict);
            }
        }
        Ok(())
    }

    /// All managed state mutations use the same lock order and current authority.
    pub(super) async fn managed_tx(
        &self,
        actor: &Actor,
        thread_id: Uuid,
        approval: bool,
    ) -> Result<(JournalTransaction, Actor, Thread), StoreError> {
        let (mut tx, actor) = self.begin(actor, ApiScope::AgentsWrite, true).await?;
        self.invoke(&mut tx, &actor).await?;
        if approval && !actor.has_scope(ApiScope::AgentsApprove) {
            return Err(StoreError::Forbidden);
        }
        let thread = self.owned_thread(&mut tx, &actor, thread_id, true).await?;
        Ok((tx, actor, thread))
    }

    pub async fn wake_managed(
        &self,
        actor: &Actor,
        target: RecoveryTarget,
    ) -> Result<WakeStatus, StoreError> {
        let (mut tx, actor) = self.begin(actor, ApiScope::AgentsWrite, false).await?;
        self.invoke(&mut tx, &actor).await?;
        let thread = match target {
            RecoveryTarget::Thread(id) => self.owned_thread(&mut tx, &actor, id, false).await?,
            RecoveryTarget::Run(id) => self.owned_run(&mut tx, &actor, id, false).await?.0,
        };
        if thread.runtime_kind != Runtime::Eve || !delivery::pinned(&mut tx, thread.id).await? {
            tx.commit().await?;
            return Ok(WakeStatus::Legacy);
        }
        let head = delivery::load(&mut tx, thread.id)
            .await?
            .ok_or(StoreError::Conflict)?;
        if head.stage == Stage::Idle
            && delivery::pending(&mut tx, thread.id).await?.is_empty()
            && delivery::pending_cancellations(&mut tx, thread.id)
                .await?
                .is_empty()
        {
            tx.commit().await?;
            return Ok(WakeStatus::NoWork);
        }
        tx.commit().await?;
        Ok(self
            .hosted()?
            .drainer
            .try_wake(self.clone(), actor, thread.id)
            .await)
    }

    pub(crate) async fn recover_managed_loop(
        &self,
        actor: &Actor,
        run_id: Uuid,
        approval: Option<Uuid>,
    ) -> Result<Option<RunSession>, StoreError> {
        if self.loop_binding.is_none() {
            return Err(StoreError::Forbidden);
        }
        let (mut tx, actor) = self.begin(actor, ApiScope::AgentsWrite, true).await?;
        self.invoke(&mut tx, &actor).await?;
        let (thread, run) = self.owned_run(&mut tx, &actor, run_id, true).await?;
        if !delivery::pinned(&mut tx, thread.id).await? {
            return Ok(None);
        }
        let id = approval.unwrap_or(run.id);
        if let Some(approval_id) = approval {
            if !actor.has_scope(ApiScope::AgentsApprove) {
                return Err(StoreError::Forbidden);
            }
            let Some(input) = delivery::approval(&mut tx, thread.id, approval_id).await? else {
                return Ok(None);
            };
            self.check_reviewer(&mut tx, &actor, input.id, input.approved)
                .await?;
        }
        if delivery::subscription(&mut tx, thread.id, id)
            .await?
            .is_none()
        {
            return Ok(None);
        }
        tx.commit().await?;
        self.subscribe_managed(actor, run, id).await.map(Some)
    }

    async fn check_reviewer(
        &self,
        tx: &mut JournalTransaction,
        actor: &Actor,
        id: Uuid,
        approved: bool,
    ) -> Result<Option<String>, StoreError> {
        if let Some(binding) = &self.loop_binding {
            return crate::loops::decision_reviewer(
                tx,
                actor,
                binding.run_id,
                id,
                if approved { "approve" } else { "deny" },
            )
            .await
            .map(Some);
        }
        Ok(None)
    }

    pub(super) async fn managed_approval(
        &self,
        mut tx: JournalTransaction,
        actor: Actor,
        thread: Thread,
        run: Run,
        approval: Approval,
        decision: approval_service::Decision,
    ) -> Result<RunSession, StoreError> {
        self.invoke(&mut tx, &actor).await?;
        if !actor.has_scope(ApiScope::AgentsApprove) {
            return Err(StoreError::Forbidden);
        }
        if !self.runtime(thread.runtime_kind)?.supports_delivery_queue() {
            return Err(unavailable());
        }
        let approved = matches!(decision, approval_service::Decision::Approved);
        let request = parse_id(&approval.redacted_input_summary["details"]["runtimeRequestId"])?;
        let reviewer = self
            .check_reviewer(&mut tx, &actor, approval.id, approved)
            .await?;
        let id = approval.id;
        if let Some(existing) = delivery::approval(&mut tx, thread.id, id).await? {
            if existing.approved != approved
                || existing.run_id != run.id
                || existing.request_id != request
            {
                return Err(StoreError::Conflict);
            }
        } else {
            let managed_origin = delivery::subscription(&mut tx, thread.id, run.id)
                .await?
                .is_some_and(|subscription| subscription.run_id == run.id);
            if !managed_origin {
                return Err(StoreError::Conflict);
            }
            let resolution = approval_service::Service::new(self.database.clone())
                .with_clock(self.now.clone())
                .resolve_queued_in(&mut tx, &actor, id, decision, managed_origin)
                .await;
            let result = match resolution {
                Ok(result) => result,
                Err(error) => {
                    if matches!(&error,StoreError::Approval(e) if e.code == forge_core::agents::approval::Code::ApprovalExpired)
                    {
                        tx.commit().await?;
                    }
                    return Err(error);
                }
            };
            if let Some(reviewer) = reviewer {
                sqlx::query(
                    "UPDATE agent_approvals SET resolved_by_user_id=$2 WHERE id=$1 AND run_id=$3",
                )
                .bind(id)
                .bind(reviewer)
                .bind(run.id)
                .execute(&mut *tx)
                .await?;
            }
            delivery::accept(
                &mut tx,
                thread.id,
                run.id,
                id,
                request,
                approved,
                result.event.sequence,
            )
            .await?;
        }
        tx.commit().await?;
        self.subscribe_managed(actor, run, id).await
    }

    pub(super) async fn wake_after_cancel(
        &self,
        actor: Actor,
        thread: Uuid,
        run: Uuid,
    ) -> Result<(), StoreError> {
        let drainer = &self.hosted()?.drainer;
        let mut status = drainer.try_wake(self.clone(), actor.clone(), thread).await;
        // The loop executor owns the claim which authorizes native cancellation.
        // Keep that claim until the runtime has confirmed the cancellation and
        // its resulting delivery boundary has been acknowledged.
        if self.loop_binding.is_some() {
            let mut wake_at = tokio::time::Instant::now() + Duration::from_secs(2);
            loop {
                if status == drainer::WakeStatus::Stopping {
                    return Err(StoreError::LoopPolicy("UNCERTAIN_EXECUTION"));
                }
                let (mut tx, fresh) = self.begin(&actor, ApiScope::AgentsWrite, false).await?;
                self.owned_run(&mut tx, &fresh, run, false).await?;
                let idle = delivery::load(&mut tx, thread)
                    .await?
                    .is_some_and(|head| head.stage == Stage::Idle);
                let confirmed = !delivery::pending_cancellations(&mut tx, thread)
                    .await?
                    .contains(&run);
                tx.commit().await?;
                if idle && confirmed {
                    return Ok(());
                }
                if tokio::time::Instant::now() >= wake_at {
                    status = drainer.try_wake(self.clone(), fresh, thread).await;
                    wake_at = tokio::time::Instant::now() + Duration::from_secs(2);
                }
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
        }
        Ok(())
    }

    pub(super) async fn subscribe_managed(
        &self,
        actor: Actor,
        run: Run,
        id: Uuid,
    ) -> Result<RunSession, StoreError> {
        self.hosted()?
            .drainer
            .try_wake(self.clone(), actor.clone(), run.thread_id)
            .await;
        let follower = Follower {
            service: self.clone(),
            actor,
            thread: run.thread_id,
            run: run.id,
            id,
            after: None,
            buffered: VecDeque::new(),
            done: false,
            wake_at: tokio::time::Instant::now() + Duration::from_secs(2),
            until: tokio::time::Instant::now() + Duration::from_secs(960),
        };
        let events = Box::pin(futures_util::stream::try_unfold(
            follower,
            |mut f| async move {
                loop {
                    if let Some(event) = f.buffered.pop_front() {
                        f.after = Some(event.sequence);
                        return Ok(Some((event, f)));
                    }
                    if f.done {
                        return Ok(None);
                    }
                    if tokio::time::Instant::now() >= f.until {
                        return Err(unavailable());
                    }
                    f.read().await?;
                    if f.buffered.is_empty() && !f.done {
                        tokio::time::sleep(Duration::from_millis(150)).await;
                    }
                }
            },
        ));
        Ok(RunSession { run, events })
    }

    pub(super) async fn managed_context(
        &self,
        actor: &Actor,
        lease: &Lease,
        run_id: Uuid,
        approval: bool,
    ) -> Result<runtime::Context, StoreError> {
        let (mut tx, actor, thread) = self.managed_tx(actor, lease.thread_id, approval).await?;
        let current = delivery::guard(&mut tx, lease).await?;
        let (_, run) = self.owned_run(&mut tx, &actor, run_id, true).await?;
        if !approval
            && run_id != lease.run_id
            && !delivery::pending_cancellations(&mut tx, thread.id)
                .await?
                .contains(&run_id)
        {
            return Err(StoreError::Conflict);
        }
        if run.thread_id != thread.id
            || thread.runtime_kind != Runtime::Eve
            || !self.runtime(thread.runtime_kind)?.supports_delivery_queue()
        {
            return Err(StoreError::Conflict);
        }
        if self.loop_binding.is_some()
            && (approval || current.plan.is_some())
            && !actor
                .loop_scope
                .as_ref()
                .is_some_and(|scope| scope.cancelling)
        {
            for pending in delivery::pending(&mut tx, thread.id).await? {
                if pending.run_id == run_id {
                    self.check_reviewer(&mut tx, &actor, pending.id, pending.approved)
                        .await?;
                }
            }
        }
        let deadline = delivery::deadline(&mut tx, thread.id, run.id).await?;
        tx.commit().await?;
        let checkpoint = Arc::new(ManagedCheckpoint {
            service: self.clone(),
            actor: actor.clone(),
            lease: lease.clone(),
            run_id,
            approval: approval && current.plan.is_some(),
            expected: tokio::sync::Mutex::new(thread.runtime_session_id.clone()),
        });
        Ok(stream::context_with_checkpoint(
            &actor, &thread, &run, deadline, None, checkpoint,
        ))
    }

    pub(super) async fn managed_event(
        &self,
        actor: &Actor,
        lease: &Lease,
        event: Value,
    ) -> Result<(), StoreError> {
        let (mut tx, actor, thread) = self.managed_tx(actor, lease.thread_id, false).await?;
        let current = delivery::guard(&mut tx, lease).await?;
        if !matches!(current.stage, Stage::Active | Stage::Draining) {
            return Err(StoreError::Conflict);
        }
        let (_, mut run) = self.owned_run(&mut tx, &actor, lease.run_id, true).await?;
        let persisted = self
            .persist_event_in(&mut tx, &actor, &thread, &mut run, event, true)
            .await?;
        if current.stage == Stage::Active
            && persisted.as_ref().is_some_and(|e| {
                matches!(
                    e.kind.as_str(),
                    "run.completed" | "run.cancelled" | "run.failed"
                )
            })
        {
            delivery::draining(&mut tx, lease).await?;
        }
        tx.commit().await
    }

    pub(super) async fn managed_park(
        &self,
        actor: &Actor,
        lease: &Lease,
        boundary: &DrainBoundary,
        final_cursor: &str,
    ) -> Result<(), StoreError> {
        let (mut tx, actor, thread) = self.managed_tx(actor, lease.thread_id, false).await?;
        let current = delivery::guard(&mut tx, lease).await?;
        let runtime = self.runtime(thread.runtime_kind)?;
        let continuation = runtime
            .input_continuation(final_cursor)
            .ok_or(StoreError::Conflict)?;
        if runtime
            .cursor_run_id(final_cursor)
            .and_then(|id| Uuid::parse_str(&id).ok())
            != Some(lease.run_id)
            || continuation.owner_run_id != boundary.execution.run_id.to_string()
            || continuation.head_run_id != boundary.conversation.head_run_id.to_string()
            || thread.id != boundary.conversation.conversation_id
            || boundary.delivery.run_id != lease.run_id
            || current
                .admission
                .as_ref()
                .is_none_or(|r| r.input_generation != boundary.delivery.input_generation)
        {
            return Err(StoreError::Conflict);
        }
        let (_, run) = self.owned_run(&mut tx, &actor, lease.run_id, true).await?;
        let final_state = match (
            run.state,
            boundary.delivery.cancelled,
            boundary.delivery.phase,
        ) {
            (RunState::Cancelled, _, _) => RunState::Cancelled,
            (RunState::Failed, _, _) => RunState::Failed,
            (_, true, _) | (_, _, DeliveryPhase::Cancelled) => RunState::Cancelled,
            (_, _, DeliveryPhase::Failed) => RunState::Failed,
            (_, false, DeliveryPhase::Waiting) => RunState::WaitingForApproval,
            (_, false, DeliveryPhase::Complete) => RunState::Completed,
            _ => return Err(StoreError::Conflict),
        };
        if run.state != final_state {
            runs::update_in(
                &mut tx,
                run.id,
                &RunPatch {
                    state: Some(final_state),
                    completed_at: Some(if terminal(final_state) {
                        Some(self.time())
                    } else {
                        None
                    }),
                    ..Default::default()
                },
            )
            .await?;
        }
        if let Some(plan) = &current.plan
            && !matches!(final_state, RunState::Cancelled | RunState::Failed)
        {
            let members: HashSet<_> = plan.intent_ids.iter().copied().collect();
            let mut origins = HashSet::new();
            for input in delivery::pending(&mut tx, thread.id).await? {
                if input.run_id != run.id && members.contains(&input.id) {
                    origins.insert(input.run_id);
                }
            }
            for origin in origins {
                let (_, original) = self.owned_run(&mut tx, &actor, origin, true).await?;
                if terminal(original.state) || continuation.pending_inputs {
                    continue;
                }
                let pending:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM agent_approvals WHERE run_id=$1 AND state='pending')")
                    .bind(origin).fetch_one(&mut *tx).await?;
                if !pending {
                    runs::update_in(
                        &mut tx,
                        origin,
                        &RunPatch {
                            state: Some(RunState::Completed),
                            completed_at: Some(Some(self.time())),
                            ..Default::default()
                        },
                    )
                    .await?;
                    forge_event(
                        &mut tx,
                        &original,
                        &format!("handoff:{}:completed", plan.id),
                        "run.completed",
                        self.time(),
                        json!({}),
                    )
                    .await?;
                }
            }
        }
        threads::update_in(
            &mut tx,
            &actor.workspace_id,
            thread.id,
            &ThreadPatch {
                runtime_session_id: Some(Some(final_cursor.to_owned())),
                last_activity_at: Some(self.time()),
                ..Default::default()
            },
        )
        .await?;
        delivery::park(&mut tx, lease, boundary, final_cursor).await?;
        tx.commit().await
    }

    pub(super) async fn managed_install_plan(
        &self,
        actor: &Actor,
        lease: &Lease,
        plan: &HandoffPlan,
    ) -> Result<Lease, StoreError> {
        let (mut tx, actor, thread) = self.managed_tx(actor, lease.thread_id, true).await?;
        delivery::guard(&mut tx, lease).await?;
        let (_, run) = self
            .owned_run(&mut tx, &actor, plan.activation_run_id, true)
            .await?;
        if run.thread_id != thread.id
            || delivery::deadline(&mut tx, thread.id, run.id).await?
                <= self.time().timestamp_millis()
            || !matches!(
                run.state,
                RunState::WaitingForApproval | RunState::Completed
            )
            || run.requested_selection["provider"] != plan.authority.provider
            || run.resolved_model_id.as_deref() != Some(plan.authority.model_id.as_str())
            || json!(run.reasoning_effort.unwrap_or(Effort::Medium))
                != plan.authority.reasoning_effort
        {
            return Err(StoreError::Conflict);
        }
        if self.loop_binding.is_some() {
            for input in delivery::pending(&mut tx, thread.id).await? {
                if plan.intent_ids.contains(&input.id) {
                    self.check_reviewer(&mut tx, &actor, input.id, input.approved)
                        .await?;
                }
            }
        }
        let next = delivery::activate(&mut tx, lease, plan, run.state, run.completed_at).await?;
        runs::update_in(
            &mut tx,
            run.id,
            &RunPatch {
                state: Some(RunState::Running),
                completed_at: Some(None),
                error_code: Some(None),
                ..Default::default()
            },
        )
        .await?;
        forge_event(
            &mut tx,
            &run,
            &format!("handoff:{}:started", plan.id),
            "run.started",
            self.time(),
            json!({}),
        )
        .await?;
        tx.commit().await?;
        Ok(next)
    }

    pub(super) async fn managed_invalidate(
        &self,
        actor: &Actor,
        lease: &Lease,
    ) -> Result<Lease, StoreError> {
        let (mut tx, actor, thread) = self.managed_tx(actor, lease.thread_id, true).await?;
        let current = delivery::guard(&mut tx, lease).await?;
        let (_, run) = self.owned_run(&mut tx, &actor, lease.run_id, true).await?;
        let next = delivery::invalidate(&mut tx, lease).await?;
        if run.state == RunState::Running {
            let state = current.prior_state.ok_or(StoreError::Conflict)?;
            runs::update_in(
                &mut tx,
                run.id,
                &RunPatch {
                    state: Some(state),
                    completed_at: Some(current.prior_completed_at),
                    ..Default::default()
                },
            )
            .await?;
        }
        if thread.runtime_session_id != current.final_cursor {
            threads::update_in(
                &mut tx,
                &actor.workspace_id,
                thread.id,
                &ThreadPatch {
                    runtime_session_id: Some(current.final_cursor),
                    ..Default::default()
                },
            )
            .await?;
        }
        tx.commit().await?;
        Ok(next)
    }

    // Invoked only after the runtime has fenced this Start against admission.
    pub(super) async fn managed_prevented(
        &self,
        actor: &Actor,
        lease: &Lease,
    ) -> Result<(), StoreError> {
        let (mut tx, actor, thread) = self.managed_tx(actor, lease.thread_id, false).await?;
        let current = delivery::guard(&mut tx, lease).await?;
        if current.stage != Stage::Starting {
            return Err(StoreError::Conflict);
        }
        let (_, run) = self.owned_run(&mut tx, &actor, lease.run_id, true).await?;
        if !matches!(run.state, RunState::Cancelled | RunState::Failed) {
            if self.time().timestamp_millis() < current.deadline_ms {
                return Err(StoreError::Conflict);
            }
            self.fail_managed_in(
                &mut tx,
                &run,
                lease,
                "RUN_WALL_CLOCK_LIMIT",
                "The run reached its wall-clock time limit.",
            )
            .await?;
        }
        threads::update_in(
            &mut tx,
            &actor.workspace_id,
            thread.id,
            &ThreadPatch {
                runtime_session_id: Some(current.final_cursor),
                last_activity_at: Some(self.time()),
                ..Default::default()
            },
        )
        .await?;
        delivery::cancel_unadmitted(&mut tx, lease).await?;
        tx.commit().await
    }
    async fn fail_managed_in(
        &self,
        tx: &mut JournalTransaction,
        run: &Run,
        lease: &Lease,
        code: &'static str,
        message: &'static str,
    ) -> Result<(), StoreError> {
        runs::update_in(
            tx,
            run.id,
            &RunPatch {
                state: Some(RunState::Failed),
                completed_at: Some(Some(self.time())),
                error_code: Some(Some(code.to_string())),
                ..Default::default()
            },
        )
        .await?;
        forge_event(
            tx,
            run,
            &format!("delivery:{}:failed", lease.delivery_id),
            "run.failed",
            self.time(),
            json!({"errorCode":code,"message":message}),
        )
        .await?;
        Ok(())
    }
    pub(super) async fn managed_interrupt(
        &self,
        actor: &Actor,
        lease: &Lease,
        code: &'static str,
        message: &'static str,
    ) -> Result<(), StoreError> {
        let (mut tx, actor, _) = self.managed_tx(actor, lease.thread_id, false).await?;
        delivery::guard(&mut tx, lease).await?;
        let (_, run) = self.owned_run(&mut tx, &actor, lease.run_id, true).await?;
        if !terminal(run.state) {
            self.fail_managed_in(&mut tx, &run, lease, code, message)
                .await?;
        }
        tx.commit().await
    }
}

struct ManagedCheckpoint {
    service: Service,
    actor: Actor,
    lease: Lease,
    run_id: Uuid,
    approval: bool,
    expected: tokio::sync::Mutex<Option<String>>,
}
#[async_trait]
impl runtime::Checkpoint for ManagedCheckpoint {
    async fn save(&self, cursor: String) -> Result<(), runtime::Error> {
        self.replace(Some(cursor)).await
    }
    async fn clear(&self) -> Result<(), runtime::Error> {
        self.replace(None).await
    }
}
impl ManagedCheckpoint {
    async fn replace(&self, next: Option<String>) -> Result<(), runtime::Error> {
        let replace = async {
            let mut expected = self.expected.lock().await;
            let (mut tx, actor, thread) = self
                .service
                .managed_tx(&self.actor, self.lease.thread_id, self.approval)
                .await?;
            let head = delivery::guard(&mut tx, &self.lease).await?;
            if matches!(head.stage, Stage::Parked | Stage::Idle) {
                return Err(StoreError::Conflict);
            }
            if self.run_id != self.lease.run_id || thread.runtime_session_id != *expected {
                return Err(StoreError::Conflict);
            }
            threads::update_in(
                &mut tx,
                &actor.workspace_id,
                thread.id,
                &ThreadPatch {
                    runtime_session_id: Some(next.clone()),
                    last_activity_at: Some(self.service.time()),
                    ..Default::default()
                },
            )
            .await?;
            tx.commit().await?;
            *expected = next;
            Ok(())
        };
        replace.await.map_err(|_: StoreError| {
            runtime::Error("The managed runtime checkpoint could not be saved.")
        })
    }
}

struct Follower {
    service: Service,
    actor: Actor,
    thread: Uuid,
    run: Uuid,
    id: Uuid,
    after: Option<i32>,
    buffered: VecDeque<Event>,
    done: bool,
    wake_at: tokio::time::Instant,
    until: tokio::time::Instant,
}
impl Follower {
    async fn read(&mut self) -> Result<(), StoreError> {
        // Take a thread read lock while loading both the subscription boundary
        // and its page. A concurrent admission cannot bleed a later generation
        // into the page between these two queries.
        let (mut tx, actor) = self
            .service
            .begin(&self.actor, ApiScope::AgentsWrite, false)
            .await?;
        self.service.invoke(&mut tx, &actor).await?;
        self.service
            .owned_thread(&mut tx, &actor, self.thread, false)
            .await?;
        let subscription = delivery::subscription(&mut tx, self.thread, self.id)
            .await?
            .ok_or(StoreError::Conflict)?;
        if subscription.run_id != self.run {
            return Err(StoreError::Forbidden);
        }
        let after = self
            .after
            .unwrap_or(subscription.first_sequence.saturating_sub(1));
        let page =
            events::delivery_page(&mut tx, self.run, after, subscription.final_sequence).await?;
        let through = page.last().map_or(after, |event| event.sequence);
        self.done = subscription.acknowledged
            && subscription
                .final_sequence
                .is_some_and(|last| through >= last);
        tx.commit().await?;
        self.buffered = page.into();
        if !self.done && tokio::time::Instant::now() >= self.wake_at {
            let status = self
                .service
                .hosted()?
                .drainer
                .try_wake(self.service.clone(), actor, self.thread)
                .await;
            if status == drainer::WakeStatus::Stopping {
                // Report an interrupted delivery so a loop cannot interpret
                // an early EOF as completion before the certified boundary.
                if self.service.loop_binding.is_some() {
                    return Err(StoreError::LoopPolicy("UNCERTAIN_EXECUTION"));
                }
                self.done = true;
            }
            self.wake_at = tokio::time::Instant::now() + Duration::from_secs(2);
        }
        Ok(())
    }
}
