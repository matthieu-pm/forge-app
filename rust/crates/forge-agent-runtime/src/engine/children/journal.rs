use super::*;
use crate::{Error, engine::Journal};
use async_trait::async_trait;
use tokio::sync::Mutex;

pub(super) struct Aggregate<'a> {
    journal: &'a dyn Journal,
    current: Mutex<Current>,
}
struct Current {
    root: State,
    poisoned: bool,
}

impl<'a> Aggregate<'a> {
    pub fn new(root: State, journal: &'a dyn Journal) -> Self {
        Self {
            journal,
            current: Mutex::new(Current {
                root,
                poisoned: false,
            }),
        }
    }
    pub fn slot<'b>(&'b self, id: &'b str) -> ChildJournal<'b, 'a> {
        ChildJournal { parent: self, id }
    }
    pub fn finish(self) -> Result<State> {
        let current = self.current.into_inner();
        if current.poisoned {
            Err(Error("The child journal must be recovered."))
        } else {
            Ok(current.root)
        }
    }
}

pub(super) struct ChildJournal<'a, 'j> {
    parent: &'a Aggregate<'j>,
    id: &'a str,
}
impl ChildJournal<'_, '_> {
    fn index(&self, current: &Current, revision: u64) -> Result<usize> {
        if current.poisoned {
            return Err(Error("The child journal must be recovered."));
        }
        current
            .root
            .children
            .as_ref()
            .ok_or(INVALID)?
            .slots
            .iter()
            .position(|slot| {
                slot.operation_id == self.id
                    && slot
                        .state
                        .as_ref()
                        .is_some_and(|child| child.revision() == revision)
            })
            .ok_or(INVALID)
    }
    pub async fn completed(&self) -> bool {
        let current = self.parent.current.lock().await;
        !current.poisoned
            && current.root.children.as_ref().is_some_and(|b| {
                b.slots
                    .iter()
                    .any(|s| s.operation_id == self.id && s.output.is_some())
            })
    }
}

#[async_trait]
impl Journal for ChildJournal<'_, '_> {
    async fn commit(&self, expected: u64, next: &State, events: &[Value]) -> Result<()> {
        let mut current = self.parent.current.lock().await;
        let idx = self.index(&current, expected)?;
        if next.revision() != expected.checked_add(1).ok_or(INVALID)? {
            return Err(INVALID);
        }
        let mut root = current.root.clone();
        let slot = &mut root.children.as_mut().ok_or(INVALID)?.slots[idx];
        let mut delta = Charges::default();
        for event in events.iter().filter(|e| e["type"] == "step.completed") {
            slot.usage.record(&event["data"]["usage"])?;
            delta.record(&event["data"]["usage"])?;
        }
        if let Some(output) = outcome(next, events)? {
            slot.output = Some(output);
            slot.state = None;
        } else {
            slot.state = Some(Box::new(next.clone()));
        }
        let mut projected = project(&mut root, self.id, &delta)?;
        let previous = current.root.revision;
        root.revision = previous.checked_add(1).ok_or(INVALID)?;
        let exceeded = oversize(&root);
        if exceeded {
            // The child's next state cannot be retained. Atomically retire its
            // reservation and retain already-incurred model usage. The engine
            // receives an error so it cannot perform the proposed next effect.
            // Start from the prior snapshot to avoid issuing an oversized grant.
            let usage = root.children.as_ref().ok_or(INVALID)?.slots[idx]
                .usage
                .clone();
            root = current.root.clone();
            let slot = &mut root.children.as_mut().ok_or(INVALID)?.slots[idx];
            slot.state = None;
            slot.usage = usage;
            slot.output = Some(size_error());
            projected = project(&mut root, self.id, &delta)?;
            root.revision = previous.checked_add(1).ok_or(INVALID)?;
            if oversize(&root) {
                return Err(INVALID);
            }
        }
        root.validate_structure()?;
        // A lost acknowledgement forbids every sibling from issuing another
        // effect until a new worker reloads the authoritative parent snapshot.
        current.poisoned = true;
        self.parent
            .journal
            .commit(previous, &root, &projected)
            .await?;
        current.root = root;
        current.poisoned = false;
        if exceeded {
            Err(Error("The child continuation exceeds its size limit."))
        } else {
            Ok(())
        }
    }
    async fn guard(&self, revision: u64) -> Result<()> {
        let mut current = self.parent.current.lock().await;
        self.index(&current, revision)?;
        current.poisoned = true;
        self.parent.journal.guard(current.root.revision).await?;
        current.poisoned = false;
        Ok(())
    }
    async fn append(&self, revision: u64, _event: Value) -> Result<()> {
        // Child model output and intermediate tool calls are private. Guarding
        // the stream still supplies backpressure and drops a stale worker.
        self.guard(revision).await
    }
}

fn project(root: &mut State, operation: &str, delta: &Charges) -> Result<Vec<Value>> {
    let mut events = root.sync_child_inputs(operation)?;
    root.input_tokens = add(root.input_tokens, delta.input_tokens)?;
    root.output_tokens = add(root.output_tokens, delta.output_tokens)?;
    if delta.input_tokens != 0
        || delta.output_tokens != 0
        || delta.cache_read_tokens != 0
        || delta.cache_write_tokens != 0
        || delta.cost_usd.is_some()
    {
        events.push(crate::engine::turn::event(
            root,
            "step.completed",
            json!({"finishReason":"tool-calls","usage":delta.json()}),
        ));
    }
    Ok(events)
}
