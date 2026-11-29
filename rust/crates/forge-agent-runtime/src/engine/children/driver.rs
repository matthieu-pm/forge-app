use super::*;
use crate::{
    Result,
    auth::Channel,
    engine::{Engine, Journal, turn::event, workspace::Session},
    sandbox::Cancellation,
};
use futures_util::{TryStreamExt, stream::FuturesUnordered};
use std::sync::Arc;
use tokio::time::Instant;

impl Engine {
    async fn reserve_children(
        &self,
        channel: &Channel,
        state: &mut State,
        journal: &dyn Journal,
    ) -> Result<()> {
        let calls = state
            .calls
            .iter()
            .filter(|c| c.phase == CallPhase::Delegated)
            .collect::<Vec<_>>();
        if state.child.is_some() || state.children.is_some() {
            return Err(INVALID);
        }
        let limits = self.child_budget(state, calls.len())?;
        let shared = self.workspace_factory.is_some()
            && state.workspace.as_ref().is_some_and(|r| r.provisioned);
        let mut slots = Vec::with_capacity(calls.len());
        for call in calls {
            let id = operation_id(state.run_id(), state.input_generation, state.step, &call.id);
            let mut slot = Slot {
                operation_id: id.clone(),
                call_id: call.id.clone(),
                state: None,
                output: None,
                shared_workspace: shared,
                limits,
                usage: Charges::default(),
            };
            // Task-mode session limit enforcement fails immediately at a zero
            // share; it neither issues a continuation nor contacts the model.
            if limits.input == 0 || limits.output == 0 {
                let kind = if limits.input == 0 { "input" } else { "output" };
                slot.output = Some(
                    json!({"type":"error-text","value":format!("The session reached its configured {kind} token limit.")}),
                );
            } else {
                let message = call.input["message"].as_str().ok_or(INVALID)?;
                let history = vec![
                    json!({"role":"user","content":[{"type":"text","text":crate::subagent::child_prompt(message)}]}),
                ];
                let mut child = State::new(channel, history)?;
                if shared {
                    child.workspace = state.workspace.clone();
                }
                child.child = Some(Role {
                    operation_id: id,
                    output_schema: call
                        .input
                        .get("outputSchema")
                        .filter(|v| v.as_object().is_some_and(|o| !o.is_empty()))
                        .cloned(),
                    final_output: None,
                });
                slot.state = Some(Box::new(child));
            }
            slots.push(slot);
        }
        let mut next = state.clone();
        next.children = Some(Batch {
            origin_run: state.run_id().to_owned(),
            generation: state.input_generation,
            step: state.step,
            slots,
        });
        if oversize(&next) {
            for slot in &mut next.children.as_mut().ok_or(INVALID)?.slots {
                slot.state = None;
                slot.output = Some(size_error());
            }
        }
        next.validate(channel)?;
        self.commit(state, journal, next, vec![]).await
    }

    pub(in crate::engine) async fn drive_children(
        &self,
        channel: &Channel,
        state: &mut State,
        journal: &dyn Journal,
        cancellation: &Cancellation,
        deadline: Instant,
        workspace: &mut Option<Arc<Session>>,
    ) -> Result<bool> {
        if state.children.is_none() {
            self.reserve_children(channel, state, journal).await?;
        }
        let slots = &state.children.as_ref().ok_or(INVALID)?.slots;
        let jobs = slots
            .iter()
            .filter_map(|s| {
                s.state.as_ref().filter(|c| !blocked(c)).map(|child| {
                    (
                        s.operation_id.clone(),
                        s.limits,
                        s.shared_workspace,
                        child.as_ref().clone(),
                    )
                })
            })
            .collect::<Vec<_>>();
        let shared = if jobs.iter().any(|(_, _, shared, _)| *shared) {
            Some(self.ensure_workspace(state, journal, workspace).await?)
        } else {
            None
        };
        let aggregate = journal::Aggregate::new(state.clone(), journal);
        {
            let mut running = FuturesUnordered::new();
            for (id, limits, borrow, mut child) in jobs {
                let mut child_engine = self.clone();
                child_engine.max_input_tokens = limits.input;
                child_engine.max_output_tokens = limits.output;
                let workspace = if borrow {
                    Some(shared.as_ref().ok_or(INVALID)?.borrow_for_child()?)
                } else {
                    None
                };
                let aggregate = &aggregate;
                running.push(async move {
                    let view = aggregate.slot(&id);
                    // These futures borrow the owning worker. Dropping the
                    // parent stops every child before its lease is released.
                    let phase = Box::pin(child_engine.drive_with_workspace(
                        channel,
                        &mut child,
                        &view,
                        cancellation,
                        deadline,
                        workspace,
                    ))
                    .await;
                    match phase {
                        Ok(_) => Ok(()),
                        Err(_) if view.completed().await => Ok(()),
                        Err(err) => Err(err),
                    }
                });
            }
            while running.try_next().await?.is_some() {}
        }
        *state = aggregate.finish()?;
        let batch = state.children.as_ref().ok_or(INVALID)?;
        if batch.slots.iter().any(|s| s.state.is_some()) {
            if batch
                .slots
                .iter()
                .filter_map(|s| s.state.as_ref())
                .any(|s| !blocked(s))
            {
                return Err(INVALID);
            }
            let mut next = state.clone();
            let events = next.park_child_inputs()?;
            self.commit(state, journal, next, events).await?;
            return Ok(true);
        }
        let mut next = state.clone();
        let batch = next.children.take().ok_or(INVALID)?;
        let mut events = Vec::with_capacity(batch.slots.len() + 1);
        for slot in batch.slots {
            let call = next
                .calls
                .iter_mut()
                .find(|c| c.id == slot.call_id && c.phase == CallPhase::Delegated)
                .ok_or(INVALID)?;
            let output = slot.output.ok_or(INVALID)?;
            let failed = matches!(output["type"].as_str(), Some("error-text" | "error-json"));
            events.push(event(state,"action.result",json!({"result":{"callId":call.id,"kind":"tool-call","toolName":"agent","output":output},"status":if failed{"failed"}else{"completed"}})));
            call.phase = CallPhase::Complete;
            call.output = Some(output);
        }
        next.finish_child_inputs()?;
        next.validate(channel)?;
        self.commit(state, journal, next, events).await?;
        Ok(false)
    }
}
