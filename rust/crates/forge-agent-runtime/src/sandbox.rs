use crate::{Error, Result};
use async_trait::async_trait;
use std::sync::Arc;
use tokio::{
    sync::watch,
    time::{Duration, timeout},
};

pub struct Execution {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
}
/// Implementations must isolate execution from host files, credentials and the
/// network, bound output while reading it, and terminate commands on future drop.
/// No user-supplied command is ever passed to a host shell by this library.
#[async_trait]
pub trait Sandbox: Send + Sync {
    fn staging(&self) -> Option<&dyn Staging> {
        None
    }
    async fn write(&self, path: &str, content: &str) -> Result<()>;
    async fn run(&self, command: &str) -> Result<Execution>;
    async fn remove(&self, path: &str) -> Result<()>;
}
/// Persistent sandboxes reserve a provider-owned staging directory outside the
/// user's workspace. Each operation addresses a host-generated ID in one VM.
#[async_trait]
pub trait Staging: Send + Sync {
    fn path(&self, id: uuid::Uuid) -> String;
    async fn reserve(&self, id: uuid::Uuid) -> Result<()>;
    async fn put(&self, id: uuid::Uuid, filename: &str, contents: &str) -> Result<()>;
    async fn release(&self, id: uuid::Uuid) -> Result<()>;
}
/// Filesystem access is always inside the isolated sandbox. Implementations
/// bound reads before allocating, reject non-regular files, and retain the
/// Sandbox cancellation/drop guarantees. The identity changes on replacement.
#[async_trait]
pub trait Workspace: Sandbox {
    /// The owner is lending this live workspace to sibling executions. Remote
    /// providers must scope cancellation to an individual borrowed operation.
    fn share_with_children(&self) {}
    fn identity(&self) -> &str;
    fn is_usable(&self) -> bool {
        true
    }
    async fn read_text(&self, path: &str) -> Result<Option<String>>;
    async fn write_text(&self, path: &str, content: &str) -> Result<()>;
    /// The framework has already checked the caller's own file stamp. A shared
    /// provider must compare again under its write lock before replacing bytes.
    async fn replace_observed(
        &self,
        path: &str,
        observed: Option<&str>,
        content: &str,
    ) -> Result<()> {
        if self.read_text(path).await?.as_deref() != observed {
            return Err(CHANGED);
        }
        self.write_text(path, content).await
    }
}
pub(crate) const CHANGED: Error =
    Error("The file has changed since it was read. Read it again before modifying it.");
pub const FILE_LIMIT: usize = 2 * 1024 * 1024;
#[derive(Clone)]
pub struct Cancellation(watch::Sender<bool>);
impl Default for Cancellation {
    fn default() -> Self {
        Self(watch::channel(false).0)
    }
}
impl Cancellation {
    pub fn cancel(&self) {
        self.0.send_replace(true);
    }
    pub fn is_cancelled(&self) -> bool {
        *self.0.borrow()
    }
    pub async fn cancelled(&self) {
        let mut receiver = self.0.subscribe();
        loop {
            if *receiver.borrow_and_update() {
                return;
            }
            if receiver.changed().await.is_err() {
                return;
            }
        }
    }
}
pub(crate) struct Directory {
    sandbox: Arc<dyn Sandbox>,
    id: uuid::Uuid,
    relative: String,
    pub absolute: String,
    armed: bool,
}
impl Directory {
    pub fn new(sandbox: Arc<dyn Sandbox>, kind: &str) -> Self {
        let id = uuid::Uuid::new_v4();
        let relative = format!("{kind}/{id}");
        let absolute = sandbox.staging().map_or_else(
            || format!("/workspace/{relative}"),
            |staging| staging.path(id),
        );
        let armed = sandbox.staging().is_none();
        Self {
            sandbox,
            id,
            relative,
            absolute,
            armed,
        }
    }
    pub async fn reserve(&mut self) -> Result<()> {
        if let Some(staging) = self.sandbox.staging() {
            staging.reserve(self.id).await?;
            self.armed = true;
        }
        Ok(())
    }
    pub async fn write(&self, filename: &str, contents: &str) -> Result<()> {
        if let Some(staging) = self.sandbox.staging() {
            staging.put(self.id, filename, contents).await
        } else {
            self.sandbox
                .write(&format!("{}/{filename}", self.relative), contents)
                .await
        }
    }
    // Hand off before the first await. A caller that times out or disappears
    // cannot abandon a submitted release. Only the provider holds its retry
    // state, tied to the exact session; dropping the VM owner still stops it.
    fn submit_cleanup(&mut self) -> Option<tokio::task::JoinHandle<Result<()>>> {
        if !self.armed {
            return None;
        }
        let runtime = tokio::runtime::Handle::try_current().ok()?;
        self.armed = false;
        let sandbox = self.sandbox.clone();
        let id = self.id;
        let relative = self.relative.clone();
        Some(runtime.spawn(async move {
            let release = async {
                if let Some(staging) = sandbox.staging() {
                    staging.release(id).await
                } else {
                    sandbox.remove(&relative).await
                }
            };
            timeout(Duration::from_secs(5), release)
                .await
                .map_err(|_| Error("Sandbox cleanup timed out."))?
        }))
    }
    pub async fn finish<T>(mut self, result: Result<T>) -> Result<T> {
        if !self.armed {
            return result;
        }
        let cleanup = self
            .submit_cleanup()
            .ok_or(Error("Sandbox cleanup is unavailable."))?
            .await
            .map_err(|_| Error("Sandbox cleanup was interrupted."))?;
        result.and_then(|value| cleanup.map(|()| value))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        drop(self.submit_cleanup());
    }
}
