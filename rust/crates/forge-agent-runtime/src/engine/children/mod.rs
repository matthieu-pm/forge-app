//! One-shot child operations live in the owning run's fenced snapshot.
mod driver;
mod journal;
use super::{
    Phase, State,
    budget::Usage,
    state::{CallPhase, INVALID},
};
use crate::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Batch {
    pub origin_run: String,
    pub generation: u64,
    pub step: u64,
    pub slots: Vec<Slot>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Slot {
    pub operation_id: String,
    pub call_id: String,
    pub state: Option<Box<State>>,
    pub output: Option<Value>,
    limits: Usage,
    shared_workspace: bool,
    usage: Charges,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Role {
    pub operation_id: String,
    pub output_schema: Option<Value>,
    pub final_output: Option<Captured>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Captured {
    pub value: Value,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Charges {
    input_tokens: u64,
    output_tokens: u64,
    cache_read_tokens: u64,
    cache_write_tokens: u64,
    cost_usd: Option<f64>,
}

const MAX: u64 = 9_007_199_254_740_991;
fn oversize(state: &State) -> bool {
    forge_core::canonical::javascript_stringify(&state.snapshot()).len() > 8 * 1024 * 1024
}
fn size_error() -> Value {
    json!({"type":"error-text","value":"The child continuation exceeds its size limit."})
}
fn add(a: u64, b: u64) -> Result<u64> {
    a.checked_add(b).filter(|n| *n <= MAX).ok_or(INVALID)
}
impl Charges {
    fn record(&mut self, usage: &Value) -> Result<()> {
        for (name, total) in [
            ("inputTokens", &mut self.input_tokens),
            ("outputTokens", &mut self.output_tokens),
            ("cacheReadTokens", &mut self.cache_read_tokens),
            ("cacheWriteTokens", &mut self.cache_write_tokens),
        ] {
            if let Some(value) = usage.get(name).filter(|v| !v.is_null()) {
                *total = add(*total, value.as_u64().ok_or(INVALID)?)?;
            }
        }
        if let Some(value) = usage.get("costUsd").filter(|v| !v.is_null()) {
            let cost = value
                .as_f64()
                .filter(|v| v.is_finite() && *v >= 0.)
                .ok_or(INVALID)?;
            self.cost_usd = Some(self.cost_usd.unwrap_or(0.) + cost).filter(|v| v.is_finite());
            if self.cost_usd.is_none() {
                return Err(INVALID);
            }
        }
        Ok(())
    }
    fn json(&self) -> Value {
        let mut usage = json!({"inputTokens":self.input_tokens,"outputTokens":self.output_tokens,
            "cacheReadTokens":self.cache_read_tokens,"cacheWriteTokens":self.cache_write_tokens});
        if let Some(cost) = self.cost_usd {
            usage["costUsd"] = json!(cost);
        }
        usage
    }
}

fn operation_id(run: &str, generation: u64, step: u64, call: &str) -> String {
    let turn = format!("{run}:{generation}:{step}");
    let mut hash = Sha256::new();
    hash.update(run);
    hash.update([0]);
    hash.update(turn);
    hash.update([0]);
    hash.update(call);
    format!("{:x}", hash.finalize())
}

pub(super) fn validate(parent: &State) -> Result<()> {
    if let Some(role) = &parent.child {
        if parent.children.is_some()
            || role.operation_id.len() != 64
            || !role
                .operation_id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || role
                .output_schema
                .as_ref()
                .is_some_and(|v| v.as_object().is_none_or(|o| o.is_empty()))
            || role.final_output.is_some() && role.output_schema.is_none()
        {
            return Err(INVALID);
        }
        if let Some(captured) = &role.final_output
            && crate::subagent::validate_final(
                role.output_schema.as_ref().ok_or(INVALID)?,
                &captured.value,
            )? != captured.value
        {
            return Err(INVALID);
        }
    }
    let Some(batch) = &parent.children else {
        return Ok(());
    };
    if batch.origin_run.is_empty()
        || batch.generation > MAX
        || batch.step > MAX
        || batch.slots.is_empty()
        || batch.slots.len() > 128
    {
        return Err(INVALID);
    }
    let delegated = parent
        .calls
        .iter()
        .filter(|c| c.phase == CallPhase::Delegated)
        .collect::<Vec<_>>();
    if delegated.len() != batch.slots.len() {
        return Err(INVALID);
    }
    let mut ids = HashSet::new();
    for (slot, call) in batch.slots.iter().zip(delegated) {
        if !ids.insert(&slot.operation_id)
            || slot.call_id != call.id
            || slot.operation_id
                != operation_id(&batch.origin_run, batch.generation, batch.step, &call.id)
            || slot.state.is_some() == slot.output.is_some()
            || slot.limits.input > MAX
            || slot.limits.output > MAX
            || slot.usage.input_tokens > MAX
            || slot.usage.output_tokens > MAX
            || slot.usage.cache_read_tokens > MAX
            || slot.usage.cache_write_tokens > MAX
            || slot
                .usage
                .cost_usd
                .is_some_and(|v| !v.is_finite() || v < 0.)
        {
            return Err(INVALID);
        }
        if let Some(child) = &slot.state {
            let role = child.child.as_ref().ok_or(INVALID)?;
            if role.operation_id != slot.operation_id
                || child.children.is_some()
                || child.binding.user != parent.binding.user
                || child.binding.workspace != parent.binding.workspace
                || child.binding.run != parent.binding.run
                || child.binding.provider != parent.binding.provider
                || child.binding.model != parent.binding.model
                || role.output_schema.as_ref()
                    != call
                        .input
                        .get("outputSchema")
                        .filter(|s| s.as_object().is_some_and(|o| !o.is_empty()))
                || slot.shared_workspace
                    && !parent
                        .workspace
                        .as_ref()
                        .zip(child.workspace.as_ref())
                        .is_some_and(|(p, c)| p.provisioned && c.provisioned && p.key == c.key)
            {
                return Err(INVALID);
            }
            child.validate_structure()?;
        }
        if let Some(output) = &slot.output {
            let value = output.get("value").ok_or(INVALID)?;
            match output["type"].as_str() {
                Some("error-text") if value.is_string() => {}
                Some("error-json") if !value.is_string() => {}
                Some("text" | "json") => {
                    if (output["type"] == "text") != value.is_string() {
                        return Err(INVALID);
                    }
                    if let Some(schema) = call
                        .input
                        .get("outputSchema")
                        .filter(|s| s.as_object().is_some_and(|o| !o.is_empty()))
                    {
                        if crate::subagent::validate_final(schema, value)? != *value {
                            return Err(INVALID);
                        }
                    } else if !value.is_string() {
                        return Err(INVALID);
                    }
                }
                _ => return Err(INVALID),
            }
        }
    }
    Ok(())
}

fn blocked(child: &State) -> bool {
    child.phase == Phase::Waiting
        || child.phase == Phase::Complete && child.pending_input.batch.is_some()
}

fn outcome(child: &State, events: &[Value]) -> Result<Option<Value>> {
    if blocked(child) {
        return Ok(None);
    }
    let output = match child.phase {
        Phase::Complete => {
            let role = child.child.as_ref().ok_or(INVALID)?;
            if let Some(captured) = &role.final_output {
                let kind = if captured.value.is_string() {
                    "text"
                } else {
                    "json"
                };
                json!({"type":kind,"value":captured.value})
            } else if role.output_schema.is_some() {
                json!({"type":"error-text","value":"The agent could not produce a result matching the requested schema."})
            } else {
                let message = child
                    .messages
                    .last()
                    .filter(|m| m["role"] == "assistant")
                    .ok_or(INVALID)?;
                let text = message["content"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        message["content"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|p| p["type"] == "text")
                            .filter_map(|p| p["text"].as_str())
                            .collect()
                    });
                json!({"type":"text","value":text})
            }
        }
        Phase::Failed | Phase::Cancelled => {
            let reason = events
                .iter()
                .find(|e| e["type"] == "turn.failed")
                .and_then(|e| e["data"]["message"].as_str())
                .unwrap_or("The child execution was cancelled.");
            json!({"type":"error-text","value":reason})
        }
        _ => return Ok(None),
    };
    Ok(Some(output))
}
