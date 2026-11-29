//! Once children borrow a live VM, individual tasks own their commands and the
//! conversation still owns the VM. Dropping an HTTP future cannot revoke a sibling.
use super::*;
use crate::sandbox::Cancellation;
use std::future::Future;
use tokio::time::{Instant, timeout};

const COMMAND_TIMEOUT_MS: u64 = 30_000;
const INTERRUPTED: Error = Error("The shared sandbox operation was interrupted.");

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Access {
    Command,
    File,
    Cleanup,
}

pub(super) struct Operation {
    pub(super) state: Arc<Remote>,
    pub(super) cancellation: Option<Cancellation>,
}
impl Operation {
    pub(super) fn owned(state: Arc<Remote>) -> Self {
        Self {
            state,
            cancellation: None,
        }
    }
    pub(super) fn guard(&self) -> CommandGuard {
        CommandGuard(self.cancellation.is_none().then(|| self.state.clone()))
    }
}
impl Remote {
    pub(super) fn quarantine(&self, milliseconds: u64) {
        let until = Instant::now() + Duration::from_millis(milliseconds);
        let mut saved = self.quarantine_until.lock().expect("sandbox quarantine");
        *saved = Some(saved.map_or(until, |old| old.max(until)));
    }
    pub(super) fn quarantined_until(&self) -> Option<Instant> {
        self.quarantine_until
            .lock()
            .expect("sandbox quarantine")
            .filter(|end| Instant::now() < *end)
    }
    fn shared_ready(&self) -> Result<()> {
        self.active()?;
        if self.quarantined_until().is_some() {
            return Err(Error(
                "An earlier shared sandbox operation has an unknown outcome.",
            ));
        }
        Ok(())
    }
}
struct CancelOnDrop(Cancellation);
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

impl VercelSandbox {
    pub(super) async fn perform<T, F, Fut>(&self, access: Access, work: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(Operation) -> Fut + Send + 'static,
        Fut: Future<Output = Result<T>> + Send + 'static,
    {
        if !self.state.shared.load(Ordering::SeqCst) {
            let _guard = self.operations.write().await;
            if !self.state.shared.load(Ordering::SeqCst) {
                return work(Operation::owned(self.state.clone())).await;
            }
        }
        let gate = self.operations.clone();
        let remote = self.state.clone();
        let cancel = Cancellation::default();
        // Cleanup already submitted for an isolated temporary directory must
        // finish, even if its caller is dropped while waiting for another upload.
        let owner = (access != Access::Cleanup).then(|| CancelOnDrop(cancel.clone()));
        let task = tokio::spawn(async move {
            let operation = Operation {
                state: remote.clone(),
                cancellation: Some(cancel.clone()),
            };
            // The independent task keeps its lock through command admission,
            // cancellation confirmation and any previously submitted file writes.
            if access == Access::Command {
                let _guard = tokio::select! {biased; ()=cancel.cancelled()=>return Err(INTERRUPTED),g=gate.read()=>g};
                remote.shared_ready()?;
                work(operation).await
            } else {
                let _guard = tokio::select! {biased; ()=cancel.cancelled()=>return Err(INTERRUPTED),g=gate.write()=>g};
                remote.shared_ready()?;
                work(operation).await
            }
        });
        let result = task.await.map_err(|_| FAILED)?;
        drop(owner);
        result
    }
}
fn command_id<'a>(value: &'a Value, session: &str) -> Result<&'a str> {
    let command = &value["command"];
    if command["sessionId"] != session {
        return Err(FAILED);
    }
    command["id"]
        .as_str()
        .filter(|s| identifier(s))
        .ok_or(FAILED)
}
impl Operation {
    async fn admitted(
        &self,
        command: &str,
        args: &[&str],
        cwd: &str,
        sudo: bool,
    ) -> Result<String> {
        let request = self.state.api.builder(Method::POST,&self.state.path("cmd")).await?
            .json(&json!({"command":command,"args":args,"cwd":cwd,"sudo":sudo,"env":{},"timeout":COMMAND_TIMEOUT_MS}));
        self.state.shared_ready()?;
        if self.cancellation.as_ref().is_some_and(|c| c.is_cancelled()) {
            return Err(INTERRUPTED);
        }
        // Only a dispatched request has an unknown execution outcome.
        let sent = async {
            let value = json_response(request.send().await.map_err(|_| FAILED)?).await?;
            Ok(command_id(&value, &self.state.session_id)?.to_owned())
        };
        sent.await
            .inspect_err(|_: &Error| self.state.quarantine(COMMAND_TIMEOUT_MS))
    }
    async fn wait_command(&self, id: &str) -> Result<i32> {
        let path = self.state.path(&format!("cmd/{id}?wait=true"));
        let value = json_response(self.state.api.request(Method::GET, &path, None).await?).await?;
        if command_id(&value, &self.state.session_id)? != id {
            return Err(FAILED);
        }
        value["command"]["exitCode"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .ok_or(FAILED)
    }
    async fn logs(&self, id: &str) -> Result<Output> {
        let path = self.state.path(&format!("cmd/{id}/logs"));
        collect_output(
            self.state.api.request(Method::GET, &path, None).await?,
            &self.state.session_id,
            Some(id),
        )
        .await
    }
    async fn signal(&self, id: &str, signal: i32) -> Result<()> {
        let path = self.state.path(&format!("cmd/{id}/kill"));
        let value = json_response(
            self.state
                .api
                .request(Method::POST, &path, Some(json!({"signal":signal})))
                .await?,
        )
        .await?;
        if command_id(&value, &self.state.session_id)? != id {
            return Err(FAILED);
        }
        Ok(())
    }
    async fn terminate(&self, id: &str) {
        for (signal, seconds) in [(15, 2), (9, 5)] {
            let stopped = timeout(Duration::from_secs(seconds), async {
                // A command may exit between our last read and this signal.
                // The exact exit receipt is sufficient even when kill races it.
                let _ = self.signal(id, signal).await;
                self.wait_command(id).await
            })
            .await;
            if matches!(stopped, Ok(Ok(_))) {
                return;
            }
        }
        self.state.quarantine(COMMAND_TIMEOUT_MS);
    }
    pub(super) async fn scoped_command(
        &self,
        command: &str,
        args: &[&str],
        cwd: &str,
        sudo: bool,
    ) -> Result<Execution> {
        let cancel = self.cancellation.as_ref().ok_or(FAILED)?;
        if cancel.is_cancelled() {
            return Err(INTERRUPTED);
        }
        // The provider picks the ID. Keep reading this one POST even if the
        // caller goes away; issuing it again could run the command twice.
        let id = self.admitted(command, args, cwd, sudo).await?;
        let finish = async {
            let (output, exit_code) = tokio::try_join!(self.logs(&id), self.wait_command(&id))?;
            self.state.active()?;
            Ok(Execution {
                stdout: output.stdout,
                stderr: output.stderr,
                exit_code,
            })
        };
        let result =
            tokio::select! {biased; ()=cancel.cancelled()=>Err(INTERRUPTED), result=finish=>result};
        if result.is_err() {
            self.terminate(&id).await;
        }
        result
    }
}
