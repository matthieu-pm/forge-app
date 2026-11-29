//! A child owns its model calls and pending input. The parent exposes opaque
//! request IDs on its own event stream and routes explicit replies back to the
//! same operation. Ordinary composer messages remain buffered for the parent.
use super::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct ChildInput {
    operation_id: String,
    local_id: String,
    issuing_run: String,
}

fn scoped_id(operation: &str, step: u64, kind: &str, local: &str) -> String {
    let mut digest = Sha256::new();
    // Length separators avoid ambiguity for provider-generated IDs.
    for part in [operation, &step.to_string(), kind, local] {
        digest.update((part.len() as u64).to_be_bytes());
        digest.update(part.as_bytes());
    }
    let mut bytes: [u8; 16] = digest.finalize()[..16].try_into().expect("SHA-256");
    bytes[6] = (bytes[6] & 15) | 0x80;
    bytes[8] = (bytes[8] & 63) | 0x80;
    Uuid::from_bytes(bytes).to_string()
}

fn projection(operation: &str, child: &State, request: &Value) -> (String, Value) {
    // Called only for locally constructed or validated child requests.
    let local = request["requestId"].as_str().unwrap_or_default();
    let call = request["action"]["callId"].as_str().unwrap_or_default();
    let id = scoped_id(operation, child.step, "input", local);
    let mut public = request.clone();
    public["requestId"] = json!(id);
    public["action"]["callId"] = if call == local {
        json!(id)
    } else {
        json!(scoped_id(operation, child.step, "call", call))
    };
    (id, public)
}

impl State {
    pub(in crate::engine) fn sync_child_inputs(&mut self, operation: &str) -> Result<Vec<Value>> {
        let slot = self
            .children
            .as_ref()
            .and_then(|batch| {
                batch
                    .slots
                    .iter()
                    .find(|slot| slot.operation_id == operation)
            })
            .ok_or(INVALID)?;
        let child = slot.state.as_deref();
        let mut current = BTreeMap::new();
        let mut fresh = Vec::new();
        if let Some(child) = child {
            for request in child.local_requests() {
                let (id, public) = projection(operation, child, &request);
                let local_id = request["requestId"].as_str().ok_or(INVALID)?;
                let route = match self.child_inputs.get(&id) {
                    Some(previous)
                        if previous.operation_id == operation && previous.local_id == local_id =>
                    {
                        previous.clone()
                    }
                    Some(_) => return Err(INVALID),
                    None => {
                        if self.issued_requests.contains_key(&id)
                            || self.question_answers.contains_key(&id)
                            || self
                                .local_requests()
                                .iter()
                                .any(|item| item["requestId"] == id)
                        {
                            return Err(INVALID);
                        }
                        if pending::is_required(&request) {
                            self.issued_requests.insert(id.clone(), public.clone());
                        }
                        fresh.push(public);
                        ChildInput {
                            operation_id: operation.to_owned(),
                            local_id: local_id.to_owned(),
                            issuing_run: self.binding.run.clone(),
                        }
                    }
                };
                if current.insert(id, route).is_some() {
                    return Err(INVALID);
                }
            }
        }
        self.child_inputs
            .retain(|_, route| route.operation_id != operation);
        self.child_inputs.extend(current);
        if self.child_inputs.len() + self.local_requests().len() > 128 {
            return Err(INVALID);
        }
        Ok(if fresh.is_empty() {
            vec![]
        } else {
            vec![event(self, "input.requested", json!({"requests":fresh}))]
        })
    }

    pub(super) fn projected_child_requests(&self) -> Vec<Value> {
        let mut requests = Vec::new();
        if let Some(batch) = &self.children {
            for slot in &batch.slots {
                if let Some(child) = slot.state.as_deref() {
                    requests.extend(
                        child
                            .local_requests()
                            .iter()
                            .map(|request| projection(&slot.operation_id, child, request).1),
                    );
                }
            }
        }
        requests
    }

    pub(super) fn validate_child_inputs(&self) -> Result<()> {
        let mut seen = HashSet::new();
        if let Some(batch) = &self.children {
            for slot in &batch.slots {
                let Some(child) = slot.state.as_deref() else {
                    continue;
                };
                for request in child.local_requests() {
                    let (id, public) = projection(&slot.operation_id, child, &request);
                    let route = self.child_inputs.get(&id).ok_or(INVALID)?;
                    if route.operation_id != slot.operation_id
                        || request["requestId"] != route.local_id
                        || Uuid::parse_str(&route.issuing_run).is_err()
                        || pending::is_required(&request)
                            && self.issued_request(&id)
                                != (route.issuing_run == self.binding.run).then_some(&public)
                        || !seen.insert(id)
                    {
                        return Err(INVALID);
                    }
                }
            }
        }
        let local = self.local_requests();
        if self.child_inputs.len() != seen.len()
            || local.len() + seen.len() > 128
            || local
                .iter()
                .any(|r| r["requestId"].as_str().is_some_and(|id| seen.contains(id)))
        {
            return Err(INVALID);
        }
        Ok(())
    }

    pub(in crate::engine) fn park_child_inputs(&mut self) -> Result<Vec<Value>> {
        if self.child_inputs.is_empty() {
            return Err(INVALID);
        }
        self.phase = Phase::Waiting;
        Ok(vec![event(
            self,
            "session.waiting",
            json!({"reason":"input-required"}),
        )])
    }

    pub(in crate::engine) fn finish_child_inputs(&mut self) -> Result<()> {
        if self.children.is_some() || !self.child_inputs.is_empty() {
            return Err(INVALID);
        }
        if self.pending_input.batch.is_some()
            || self
                .calls
                .iter()
                .any(|call| call.phase == CallPhase::Waiting)
        {
            // A local prompt follows the child results. Its resolver owns the
            // deferred payload, including content that may answer the prompt.
            return Ok(());
        }
        if let Some(deferred) = self.pending_input.deferred_input.take()
            && let Some(message) = deferred.get("message")
        {
            let prior = self.question_followup.take();
            let combined = match prior {
                Some(prior) => pending::coalesce(
                    &json!({"message":prior["content"]}),
                    &json!({"message":message}),
                )
                .map_err(|_| INVALID)?["message"]
                    .clone(),
                None => message.clone(),
            };
            self.question_followup = Some(json!({"role":"user","content":combined}));
        }
        Ok(())
    }

    pub(super) fn rebind_child_channels(&mut self) -> Result<()> {
        let Some(batch) = &mut self.children else {
            return Ok(());
        };
        for slot in &mut batch.slots {
            let Some(child) = slot.state.as_deref_mut() else {
                continue;
            };
            if child.binding.run != self.binding.run
                || child.binding.provider != self.binding.provider
                || child.binding.model != self.binding.model
            {
                if !matches!(child.phase, Phase::Waiting | Phase::Complete) {
                    return Err(INVALID);
                }
                let history =
                    State::transfer_history(child.messages.iter().skip(1).cloned().collect());
                child.messages.truncate(1);
                child.messages.extend(history);
                child.binding = self.binding.clone();
            }
        }
        Ok(())
    }

    pub(super) fn deliver_to_children(&mut self, input: &Value) -> Result<(bool, Vec<Value>)> {
        let mut groups: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        let mut own = Vec::new();
        let mut stop = false;
        if let Some(responses) = input.get("inputResponses") {
            for response in responses.as_array().ok_or(INVALID)? {
                let id = response["requestId"].as_str().ok_or(STALE)?;
                if let Some(route) = self.child_inputs.get(id) {
                    let mut translated = response.clone();
                    translated["requestId"] = json!(route.local_id);
                    groups
                        .entry(route.operation_id.clone())
                        .or_default()
                        .push(translated);
                } else {
                    own.push(response.clone());
                }
            }
        }
        let mut remainder = input.as_object().ok_or(INVALID)?.clone();
        remainder.remove("inputResponses");
        if !own.is_empty() {
            remainder.insert("inputResponses".into(), Value::Array(own));
        }
        let mut events = Vec::new();
        let mut runnable = false;
        for (operation, responses) in groups {
            let slot = self
                .children
                .as_mut()
                .and_then(|b| b.slots.iter_mut().find(|s| s.operation_id == operation))
                .ok_or(INVALID)?;
            let child = slot.state.as_deref_mut().ok_or(INVALID)?;
            let requests = child.local_requests();
            stop |= requests
                .iter()
                .filter(|r| r["kind"] == "session-limit")
                .any(|r| {
                    responses
                        .iter()
                        .any(|a| a["requestId"] == r["requestId"] && a["optionId"] == "deny")
                });
            let (resolved, _) =
                child.deliver_local_input(&json!({"inputResponses":responses}), &[])?;
            child.revision = child.revision.checked_add(1).ok_or(INVALID)?;
            for request in requests {
                let (id, _) = projection(&operation, child, &request);
                let route = self.child_inputs.get(&id).ok_or(INVALID)?;
                if request["kind"] == "question" {
                    if let Some(answer) = child.question_answers.get(&route.local_id) {
                        self.question_answers.insert(id, answer.clone());
                    }
                } else if request["kind"] == "tool-approval"
                    && route.issuing_run != self.binding.run
                    && let Some(call) = child.calls.iter_mut().find(|call| {
                        call.request_id.as_deref() == Some(route.local_id.as_str())
                            && call.decision == Some(Decision::Approved)
                    })
                {
                    // The original receipt remains approved. A different
                    // app run cannot spend that grant on the child's write.
                    call.phase = CallPhase::Complete;
                    call.output = Some(
                        json!({"type":"execution-denied","reason":"The approval belongs to a different Forge run."}),
                    );
                }
            }
            runnable |= resolved;
            events.extend(self.sync_child_inputs(&operation)?);
        }
        if stop {
            // The source routes a child's limit reply first, then cancels its
            // parent and the other running children before applying any remainder.
            self.children = None;
            self.child_inputs.clear();
            self.budget.pending = None;
            self.compaction.active = None;
            self.pending_input = pending::clear_session_limit_prompt(&self.pending_input);
            self.pending_input.batch = None;
            self.questions.clear();
            self.close_cancelled_calls(&HashSet::new());
            self.next_call = 0;
            self.finish_answered_batch();
            self.phase = Phase::Cancelled;
            events.push(event(
                self,
                "turn.cancelled",
                json!({"reason":"session-limit-declined"}),
            ));
            events.push(event(self, "session.waiting", json!({})));
            return Ok((true, events));
        }
        if !remainder.is_empty() {
            self.pending_input.deferred_input =
                Some(match self.pending_input.deferred_input.take() {
                    Some(previous) => pending::coalesce(&previous, &Value::Object(remainder))
                        .map_err(|_| INVALID)?,
                    None => Value::Object(remainder),
                });
        }
        if runnable {
            self.phase = Phase::Tools;
        } else {
            self.phase = Phase::Complete;
            events.extend(delivery_events(self));
        }
        Ok((runnable, events))
    }
}
