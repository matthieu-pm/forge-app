use super::*;
use delivery::{Current, Lease, Stage};
use futures_util::StreamExt;
use runtime::{DeliveryFrame, OpenDelivery};
use tokio::time::{Instant, sleep, timeout};

mod queue;

const LEASE_MS: i64 = 15_000;
const HEARTBEAT: Duration = Duration::from_secs(4);
const REPLAY_GRACE: Duration = Duration::from_secs(45);
const RPC_LIMIT: Duration = Duration::from_secs(45);
const RETRIES: usize = 3;

fn transport() -> StoreError {
    StoreError::Call("The managed runtime did not confirm delivery.")
}

fn cancellation_required(run: &Run) -> bool {
    run.state == RunState::Cancelled
        || run.state == RunState::Failed
            && matches!(
                run.error_code.as_deref(),
                Some("INPUT_TOKEN_LIMIT" | "OUTPUT_TOKEN_LIMIT" | "RUN_WALL_CLOCK_LIMIT")
            )
}

enum Step {
    Next,
    Done,
    Reclaim,
}

async fn rpc<T>(request: impl Future<Output = Result<T, runtime::Error>>) -> Result<T, StoreError> {
    timeout(RPC_LIMIT, request)
        .await
        .map_err(|_| transport())?
        .map_err(|_| transport())
}

struct Driver<'a> {
    service: &'a Service,
    thread: Uuid,
    runtime: Arc<dyn AgentRuntime>,
    control: watch::Receiver<Wake>,
    owned: &'a Mutex<Option<(Actor, Lease)>>,
}

pub(super) async fn release(
    service: &Service,
    actor: &Actor,
    lease: &Lease,
) -> Result<(), StoreError> {
    let (mut tx, _, _) = service.managed_tx(actor, lease.thread_id, false).await?;
    delivery::release(&mut tx, lease).await?;
    tx.commit().await
}

pub(super) async fn run(
    service: &Service,
    actor: &Actor,
    thread: Uuid,
    control: watch::Receiver<Wake>,
    owned: &Mutex<Option<(Actor, Lease)>>,
) -> Result<(), StoreError> {
    let driver = Driver {
        service,
        thread,
        control,
        runtime: service.runtime(Runtime::Eve)?,
        owned,
    };
    if !driver.runtime.supports_delivery_queue() {
        return Err(unavailable());
    }
    loop {
        match driver.run_claim(actor).await? {
            Step::Reclaim => continue,
            Step::Done | Step::Next => return Ok(()),
        }
    }
}

impl Driver<'_> {
    async fn run_claim(&self, actor: &Actor) -> Result<Step, StoreError> {
        let service = self.service;
        let thread = self.thread;
        // A fresh, authorized wake can reclaim a lease from a process that died.
        // Wait through at most one lease; a healthy owner renews it independently.
        let until = Instant::now() + Duration::from_millis(LEASE_MS as u64 + 1_000);
        let mut lease = loop {
            let (mut tx, _, _) = service.managed_tx(actor, thread, false).await?;
            let Some(current) = delivery::load(&mut tx, thread).await? else {
                return Ok(Step::Done);
            };
            if current.stage == Stage::Idle
                && delivery::pending(&mut tx, thread).await?.is_empty()
                && delivery::pending_cancellations(&mut tx, thread)
                    .await?
                    .is_empty()
            {
                return Ok(Step::Done);
            }
            let claimed = delivery::claim(&mut tx, thread, LEASE_MS).await?;
            tx.commit().await?;
            if let Some(lease) = claimed {
                break lease;
            }
            if Instant::now() >= until {
                return Ok(Step::Done);
            }
            sleep(Duration::from_millis(400)).await;
        };
        let mut owner = actor.clone();
        let mut failures = 0;
        let mut refreshed_boundary = None;
        let result = loop {
            let pinned = lease.clone();
            let authorized = owner.clone();
            *self.owned.lock().unwrap_or_else(|e| e.into_inner()) =
                Some((authorized.clone(), pinned.clone()));
            let next = tokio::select! {
                next = self.step(&mut lease, &mut owner,&mut refreshed_boundary) => next,
                error = self.heartbeat(&authorized, &pinned) => Err(error),
            };
            match next {
                Ok(Step::Next) => failures = 0,
                Ok(end) => break Ok(end),
                Err(err @ (StoreError::Call(_) | StoreError::Database(_))) => {
                    failures += 1;
                    if failures >= RETRIES {
                        break Err(err);
                    }
                    sleep(Duration::from_millis(200 * failures as u64)).await;
                }
                Err(err) => break Err(err),
            }
        };
        let _ = release(service, &owner, &lease).await;
        self.owned.lock().unwrap_or_else(|e| e.into_inner()).take();
        result
    }
    async fn heartbeat(&self, actor: &Actor, lease: &Lease) -> StoreError {
        loop {
            sleep(HEARTBEAT).await;
            let renewal = async {
                let (mut tx, _, _) = self.service.managed_tx(actor, self.thread, false).await?;
                delivery::renew(&mut tx, lease, LEASE_MS).await?;
                tx.commit().await?;
                Ok::<_, StoreError>(())
            };
            if let Err(err) = renewal.await {
                return err;
            }
        }
    }

    async fn snapshot(&self, actor: &Actor, lease: &Lease) -> Result<(Current, Run), StoreError> {
        let (mut tx, fresh, _) = self.service.managed_tx(actor, self.thread, false).await?;
        // Every step renews too; many short steps must not starve the timer.
        delivery::renew(&mut tx, lease, LEASE_MS).await?;
        let current = delivery::guard(&mut tx, lease).await?;
        let (_, run) = self
            .service
            .owned_run(&mut tx, &fresh, lease.run_id, false)
            .await?;
        tx.commit().await?;
        Ok((current, run))
    }

    async fn step(
        &self,
        lease: &mut Lease,
        owner: &mut Actor,
        refreshed_boundary: &mut Option<runtime::DrainBoundary>,
    ) -> Result<Step, StoreError> {
        let (current, run) = self.snapshot(owner, lease).await?;
        if self.cancellations(owner, lease, &current).await? {
            return Ok(Step::Next);
        }
        match current.stage {
            Stage::Idle => self
                .prepare(lease, owner, &current, refreshed_boundary)
                .await
                .map(|more| if more { Step::Next } else { Step::Done }),
            Stage::Parked => {
                let boundary = current.boundary.as_ref().ok_or(StoreError::Conflict)?;
                let ctx = self
                    .service
                    .managed_context(owner, lease, run.id, false)
                    .await?;
                if let Err(err) = rpc(self.runtime.acknowledge_drained(&ctx, boundary)).await {
                    // A cancellation can commit after the native stream read
                    // its final frame. Recover that generation once if the app
                    // has a newer cancellation than the certified snapshot.
                    if refreshed_boundary.as_ref() != Some(boundary) {
                        let (mut tx, fresh, _) =
                            self.service.managed_tx(owner, self.thread, false).await?;
                        let mut changed = false;
                        for snapshot in [&boundary.delivery, &boundary.execution] {
                            if !snapshot.cancelled {
                                let (_, affected) = self
                                    .service
                                    .owned_run(&mut tx, &fresh, snapshot.run_id, false)
                                    .await?;
                                changed |= cancellation_required(&affected);
                            }
                        }
                        if changed {
                            delivery::redrain(&mut tx, lease).await?;
                            tx.commit().await?;
                            *refreshed_boundary = Some(boundary.clone());
                            return Ok(Step::Next);
                        }
                    }
                    return Err(err);
                }
                let (mut tx, _, _) = self.service.managed_tx(owner, self.thread, false).await?;
                delivery::ack(&mut tx, lease, boundary).await?;
                tx.commit().await?;
                Ok(Step::Next)
            }
            Stage::Starting | Stage::Activating | Stage::Active | Stage::Draining => {
                self.stream(lease, owner, current, run).await
            }
        }
    }

    async fn stream(
        &self,
        lease: &mut Lease,
        owner: &mut Actor,
        current: Current,
        run: Run,
    ) -> Result<Step, StoreError> {
        let activating = current.stage == Stage::Activating;
        if activating {
            *owner = self
                .control
                .borrow()
                .control
                .clone()
                .ok_or(StoreError::Forbidden)?;
        }
        let ctx = self
            .service
            .managed_context(owner, lease, run.id, activating)
            .await?;
        let expired = self.service.time().timestamp_millis() >= current.deadline_ms;
        let cancelled = cancellation_required(&run);
        let mode = match current.stage {
            Stage::Starting => {
                if expired || cancelled {
                    match rpc(self.runtime.fence_start(&ctx)).await? {
                        runtime::StartDisposition::Prevented => {
                            self.service.managed_prevented(owner, lease).await?;
                            return Ok(Step::Reclaim);
                        }
                        runtime::StartDisposition::Admitted => OpenDelivery::Recover {
                            input_generation: 0,
                        },
                    }
                } else {
                    let start = current.start.ok_or(StoreError::Conflict)?;
                    OpenDelivery::Start {
                        message: start.message,
                        attachments: start.attachments,
                    }
                }
            }
            Stage::Activating => {
                let plan = current.plan.as_ref().ok_or(StoreError::Conflict)?;
                if cancelled {
                    self.cancel(&ctx).await?;
                }
                if expired || cancelled {
                    match self.reconcile_plan(owner, lease, plan).await? {
                        queue::PlanStatus::Invalid => {
                            *lease = self.service.managed_invalidate(owner, lease).await?;
                            return Ok(Step::Next);
                        }
                        queue::PlanStatus::Prepared => return Err(transport()),
                        queue::PlanStatus::Activated => {}
                    }
                }
                OpenDelivery::Activate { plan: plan.clone() }
            }
            Stage::Active | Stage::Draining => {
                let receipt = current.admission.as_ref().ok_or(StoreError::Conflict)?;
                OpenDelivery::Recover {
                    input_generation: receipt.input_generation,
                }
            }
            Stage::Idle | Stage::Parked => return Err(StoreError::Conflict),
        };
        if cancelled && !activating {
            self.cancel(&ctx).await?;
        }
        let session = match rpc(self.runtime.open_delivery(ctx.clone(), mode)).await {
            Ok(session) => session,
            Err(err) if activating => {
                let plan = current.plan.as_ref().ok_or(StoreError::Conflict)?;
                if self.reconcile_plan(owner, lease, plan).await? == queue::PlanStatus::Invalid {
                    *lease = self.service.managed_invalidate(owner, lease).await?;
                    return Ok(Step::Next);
                }
                return Err(err);
            }
            Err(err) => return Err(err),
        };
        if !session.admission.current_delivery {
            return Err(StoreError::Conflict);
        }
        let (mut tx, _, _) = self
            .service
            .managed_tx(owner, self.thread, activating)
            .await?;
        delivery::admit(&mut tx, lease, &session.admission).await?;
        tx.commit().await?;
        let mut frames = session.frames;
        let drain = async {
            while let Some(frame) = frames.next().await {
                match frame.map_err(|_| transport())? {
                    DeliveryFrame::Event(raw) => {
                        match self.service.managed_event(owner, lease, raw.clone()).await {
                            Err(StoreError::AgentCoordinator { code, message })
                                if matches!(code, "INPUT_TOKEN_LIMIT" | "OUTPUT_TOKEN_LIMIT") =>
                            {
                                self.service
                                    .managed_interrupt(owner, lease, code, message)
                                    .await?;
                                self.cancel(&ctx).await?;
                                self.service.managed_event(owner, lease, raw).await?;
                            }
                            result => result?,
                        }
                    }
                    DeliveryFrame::Parked {
                        boundary,
                        final_cursor,
                    } => {
                        return self
                            .service
                            .managed_park(owner, lease, &boundary, &final_cursor)
                            .await;
                    }
                }
            }
            // EOF is never a durable boundary.
            Err(transport())
        };
        let remaining = current
            .deadline_ms
            .saturating_sub(self.service.time().timestamp_millis())
            .max(0) as u64;
        // Terminal replay is allowed after the original execution deadline.
        // The private worker independently enforces that original deadline.
        let limit = Duration::from_millis(remaining).saturating_add(REPLAY_GRACE);
        tokio::select! {
            result = timeout(limit, drain) => result.map_err(|_| transport())?.map(|()| Step::Next),
            () = self.live_control(lease,owner) => unreachable!(),
        }
    }

    async fn cancel(&self, ctx: &runtime::Context) -> Result<(), StoreError> {
        rpc(self
            .runtime
            .cancel(&ctx.run_id, ctx.runtime_session_id.as_deref(), Some(ctx)))
        .await
    }

    async fn cancellations(
        &self,
        owner: &Actor,
        lease: &Lease,
        current: &Current,
    ) -> Result<bool, StoreError> {
        // A Start with an unknown admission must first use the atomic remote
        // fence. Delay older cancellations until this Start's ordering is known.
        if current.stage == Stage::Starting {
            return Ok(false);
        }
        let (mut tx, _, _) = self.service.managed_tx(owner, self.thread, false).await?;
        delivery::guard(&mut tx, lease).await?;
        let pending = delivery::pending_cancellations(&mut tx, self.thread).await?;
        tx.commit().await?;
        for run in pending {
            let affects_boundary = current
                .boundary
                .as_ref()
                .is_some_and(|b| b.execution.run_id == run || b.delivery.run_id == run);
            if affects_boundary && matches!(current.stage, Stage::Idle | Stage::Parked) {
                // Mark the old certificate dirty before the request. A crash
                // can then only replay a cancellation and its exact generation.
                let (mut tx, _, _) = self.service.managed_tx(owner, self.thread, false).await?;
                delivery::redrain(&mut tx, lease).await?;
                tx.commit().await?;
                return Ok(true);
            }
            let ctx = self
                .service
                .managed_context(owner, lease, run, false)
                .await?;
            self.cancel(&ctx).await?;
            if affects_boundary && current.stage == Stage::Activating {
                // An invalidated activation restores this old boundary. Keep
                // the receipt outstanding until we know which delivery won.
                continue;
            }
            let (mut tx, _, _) = self.service.managed_tx(owner, self.thread, false).await?;
            delivery::record_cancelled(&mut tx, lease, run).await?;
            tx.commit().await?;
        }
        Ok(false)
    }
}
