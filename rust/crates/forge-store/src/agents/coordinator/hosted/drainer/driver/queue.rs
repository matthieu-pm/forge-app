use super::*;
use runtime::{HandoffPlan, IntentReceipt, IntentState, Preparation, QueuedInput};

#[derive(PartialEq, Eq)]
pub(super) enum PlanStatus {
    Prepared,
    Activated,
    Invalid,
}

impl Driver<'_> {
    async fn inputs(
        &self,
        actor: &Actor,
        lease: &Lease,
    ) -> Result<Vec<delivery::Input>, StoreError> {
        let (mut tx, _, _) = self.service.managed_tx(actor, self.thread, true).await?;
        delivery::guard(&mut tx, lease).await?;
        let inputs = delivery::pending(&mut tx, self.thread).await?;
        tx.commit().await?;
        Ok(inputs)
    }

    async fn send_input(
        &self,
        actor: &Actor,
        lease: &Lease,
        input: &delivery::Input,
    ) -> Result<IntentReceipt, StoreError> {
        // Queueing is an action on the original run, even while another
        // delivery owns the model stream. It does not touch the live cursor.
        let ctx = self
            .service
            .managed_context(actor, lease, input.run_id, true)
            .await?;
        let queued = QueuedInput {
            intent_id: input.id,
            conversation_id: self.thread,
            request_id: input.request_id,
            approved: input.approved,
        };
        let receipt = rpc(self.runtime.enqueue_input(&ctx, &queued)).await?;
        let (mut tx, _, _) = self.service.managed_tx(actor, self.thread, true).await?;
        delivery::record_enqueue(&mut tx, lease, &receipt).await?;
        tx.commit().await?;
        Ok(receipt)
    }

    async fn enqueue(&self, actor: &Actor, lease: &Lease) -> Result<(), StoreError> {
        for input in self
            .inputs(actor, lease)
            .await?
            .iter()
            .filter(|i| i.receipt.is_none())
        {
            self.send_input(actor, lease, input).await?;
        }
        Ok(())
    }

    pub(super) async fn live_control(&self, lease: &Lease, owner: &Actor) {
        let mut wakes = self.control.clone();
        let mut cancellation_sent = false;
        loop {
            if let Ok((current, run)) = self.snapshot(owner, lease).await {
                // Cancellation needs only write authority. It also applies
                // to an older run whose canonical reply is still in the FIFO.
                let _ = self.cancellations(owner, lease, &current).await;
                if !cancellation_sent
                    && cancellation_required(&run)
                    && let Ok(ctx) = self
                        .service
                        .managed_context(owner, lease, run.id, false)
                        .await
                {
                    cancellation_sent = self.cancel(&ctx).await.is_ok();
                }
            }
            let actor = wakes.borrow_and_update().control.clone();
            if let Some(actor) = actor {
                // Control transport/permission failure leaves the FIFO intact.
                // The stream remains owned by its separately authorized actor.
                let _ = self.enqueue(&actor, lease).await;
            }
            tokio::select! {
                _ = sleep(Duration::from_secs(2)) => {}
                _ = wakes.changed() => {}
            }
        }
    }

    pub(super) async fn prepare(
        &self,
        lease: &mut Lease,
        owner: &mut Actor,
        current: &Current,
        refreshed_boundary: &mut Option<runtime::DrainBoundary>,
    ) -> Result<bool, StoreError> {
        let Some(actor) = self.control.borrow().control.clone() else {
            return Ok(false);
        };
        self.enqueue(&actor, lease).await?;
        let pending = self.inputs(&actor, lease).await?;
        let Some(first) = pending.first() else {
            return Ok(false);
        };
        let boundary = current.boundary.as_ref().ok_or(StoreError::Conflict)?;
        let ctx = self
            .service
            .managed_context(&actor, lease, first.run_id, true)
            .await?;
        let prepared = rpc(self.runtime.prepare_handoff(&ctx, &boundary.conversation)).await?;
        let plan = match prepared {
            Preparation::AwaitingDrain => {
                if refreshed_boundary.as_ref() == Some(boundary) {
                    return Err(transport());
                }
                let (mut tx, _, _) = self.service.managed_tx(&actor, self.thread, true).await?;
                delivery::redrain(&mut tx, lease).await?;
                tx.commit().await?;
                *refreshed_boundary = Some(boundary.clone());
                return Ok(true);
            }
            Preparation::Empty => {
                // Prepare expires invalid originals under the native lock.
                // Obtain evidence for each app receipt before closing it.
                for input in &pending {
                    self.send_input(&actor, lease, input).await?;
                }
                if self.inputs(&actor, lease).await?.is_empty() {
                    return Ok(false);
                }
                return Err(transport());
            }
            Preparation::Ready { plan } => plan,
        };
        if &plan.boundary != boundary {
            return Err(StoreError::Conflict);
        }
        // Invalid originals may have been removed during native preparation.
        // Reconcile only the prefix through the frozen anchor(s); later
        // arrivals cannot alter or substitute this batch.
        for input in pending.iter().take_while(|i| {
            i.receipt
                .as_ref()
                .is_some_and(|r| r.sequence <= plan.prefix_end_sequence)
        }) {
            if !plan.intent_ids.contains(&input.id) {
                let receipt = self.send_input(&actor, lease, input).await?;
                if !matches!(receipt.state, IntentState::Cancelled | IntentState::Expired) {
                    return Err(StoreError::Conflict);
                }
            }
        }
        *lease = self
            .service
            .managed_install_plan(&actor, lease, &plan)
            .await?;
        *owner = actor;
        Ok(true)
    }

    pub(super) async fn reconcile_plan(
        &self,
        actor: &Actor,
        lease: &Lease,
        plan: &HandoffPlan,
    ) -> Result<PlanStatus, StoreError> {
        let ctx = self
            .service
            .managed_context(actor, lease, plan.activation_run_id, true)
            .await?;
        // If activation already committed, the old fence will be rejected.
        // Only the original immutable input receipts decide this ambiguity.
        let _ = rpc(self.runtime.prepare_handoff(&ctx, &plan.conversation)).await;
        let pending = self.inputs(actor, lease).await?;
        let mut activated = 0;
        let mut invalid = false;
        for id in &plan.intent_ids {
            let Some(input) = pending.iter().find(|i| i.id == *id) else {
                // A previous probe may have durably closed an invalid original
                // before the app transaction restored the old delivery.
                invalid = true;
                continue;
            };
            let receipt = self.send_input(actor, lease, input).await?;
            match receipt.state {
                IntentState::Activated
                    if receipt.handoff_id == Some(plan.id)
                        && receipt.activation_run_id == Some(plan.activation_run_id) =>
                {
                    activated += 1
                }
                IntentState::Prepared if receipt.handoff_id == Some(plan.id) => {}
                IntentState::Cancelled
                | IntentState::Expired
                | IntentState::Queued
                | IntentState::Prepared => invalid = true,
                IntentState::Activated => return Err(StoreError::Conflict),
            }
        }
        if activated == plan.intent_ids.len() && activated > 0 {
            Ok(PlanStatus::Activated)
        } else if activated != 0 {
            Err(StoreError::Conflict)
        } else if invalid {
            Ok(PlanStatus::Invalid)
        } else {
            Ok(PlanStatus::Prepared)
        }
    }
}
