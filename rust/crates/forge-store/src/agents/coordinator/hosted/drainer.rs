//! Process-owned managed delivery. HTTP/SSE consumers only tail the journal.
use super::*;
use crate::agents::delivery;
use std::{collections::HashMap, sync::Mutex, time::Duration};
use tokio::{
    sync::watch,
    task::JoinHandle,
    time::{Instant, timeout_at},
};

mod driver;

const MAX_DRIVERS: usize = 32;
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WakeStatus {
    NoWork,
    Legacy,
    AlreadyRunning,
    Busy,
    Stopping,
    Started,
}

#[derive(Default)]
pub(super) struct Drainer {
    registry: Arc<Mutex<Registry>>,
}

#[derive(Default)]
struct Registry {
    stopping: bool,
    tasks: HashMap<Uuid, Entry>,
}

struct Entry {
    instance: Uuid,
    wake: watch::Sender<Wake>,
    stop: watch::Sender<()>,
    loop_claim: Option<watch::Receiver<()>>,
    task: JoinHandle<()>,
}

#[derive(Clone)]
struct Wake {
    recovery: Actor,
    control: Option<Actor>,
}

impl Drainer {
    pub(super) async fn try_wake(
        &self,
        service: Service,
        actor: Actor,
        thread: Uuid,
    ) -> WakeStatus {
        let authorized = async {
            let (mut tx, actor, owned) = service.managed_tx(&actor, thread, false).await?;
            if owned.runtime_kind != Runtime::Eve || !delivery::pinned(&mut tx, thread).await? {
                return Ok(Err(WakeStatus::Legacy));
            }
            let current = delivery::load(&mut tx, thread)
                .await?
                .ok_or(StoreError::Conflict)?;
            let needed = current.stage != delivery::Stage::Idle
                || !delivery::pending(&mut tx, thread).await?.is_empty()
                || !delivery::pending_cancellations(&mut tx, thread)
                    .await?
                    .is_empty();
            tx.commit().await?;
            Ok::<_, StoreError>(if needed {
                Ok(actor)
            } else {
                Err(WakeStatus::NoWork)
            })
        }
        .await;
        let actor = match authorized {
            Ok(Ok(actor)) => actor,
            Ok(Err(status)) => return status,
            Err(_) => return WakeStatus::NoWork,
        };
        let mut registry = self.registry.lock().unwrap_or_else(|e| e.into_inner());
        if registry.stopping {
            return WakeStatus::Stopping;
        }
        registry.tasks.retain(|_, entry| !entry.task.is_finished());
        if registry.tasks.get(&thread).is_some_and(|entry| {
            entry
                .loop_claim
                .as_ref()
                .is_some_and(|end| end.has_changed().is_err())
        }) && let Some(expired) = registry.tasks.remove(&thread)
        {
            expired.task.abort();
        }
        let control = actor
            .has_scope(ApiScope::AgentsApprove)
            .then(|| actor.clone());
        if let Some(entry) = registry.tasks.get(&thread) {
            // A fresh approving caller can drive control requests. The actor
            // already streaming the current run retains that run's identity.
            entry.wake.send_modify(|prior| {
                prior.recovery = actor.clone();
                if control.is_some() {
                    prior.control = control;
                }
            });
            return WakeStatus::AlreadyRunning;
        }
        if registry.tasks.len() >= MAX_DRIVERS {
            return WakeStatus::Busy;
        }
        let instance = Uuid::new_v4();
        let (wake, mut woken) = watch::channel(Wake {
            recovery: actor,
            control,
        });
        let (stop, mut stopped) = watch::channel(());
        let loop_claim = service.loop_binding.as_ref().map(|b| b.claim_ended.clone());
        let end = loop_claim.clone();
        let shared = self.registry.clone();
        let task = tokio::spawn(async move {
            let owned = Mutex::new(None);
            let claim_ended = async move {
                match end {
                    Some(mut claim) => {
                        let _ = claim.changed().await;
                    }
                    None => std::future::pending().await,
                }
            };
            tokio::pin!(claim_ended);
            loop {
                let actor = woken.borrow_and_update().recovery.clone();
                let mut interrupted = false;
                tokio::select! {
                    biased;
                    _ = stopped.changed() => interrupted = true,
                    _ = &mut claim_ended => interrupted = true,
                    _ = driver::run(&service, &actor, thread, woken.clone(), &owned) => {}
                }
                if interrupted {
                    let holding = owned.lock().unwrap_or_else(|e| e.into_inner()).take();
                    if let Some((authorized, lease)) = holding {
                        let _ = driver::release(&service, &authorized, &lease).await;
                    }
                }
                let mut registry = shared.lock().unwrap_or_else(|e| e.into_inner());
                if registry.tasks.get(&thread).map(|e| e.instance) != Some(instance) {
                    break;
                }
                // A wake racing the last SQL read must be consumed by this
                // driver or by a newly registered one, never dropped in between.
                if !interrupted && woken.has_changed().unwrap_or(false) {
                    continue;
                }
                registry.tasks.remove(&thread);
                break;
            }
        });
        registry.tasks.insert(
            thread,
            Entry {
                instance,
                wake,
                stop,
                loop_claim,
                task,
            },
        );
        WakeStatus::Started
    }

    pub(super) async fn shutdown(&self) {
        let tasks = {
            let mut registry = self.registry.lock().unwrap_or_else(|e| e.into_inner());
            registry.stopping = true;
            std::mem::take(&mut registry.tasks)
        };
        for entry in tasks.values() {
            entry.stop.send_replace(());
        }
        let deadline = Instant::now() + SHUTDOWN_GRACE;
        for mut entry in tasks.into_values() {
            if timeout_at(deadline, &mut entry.task).await.is_err() {
                entry.task.abort();
                let _ = entry.task.await;
            }
        }
    }
}
