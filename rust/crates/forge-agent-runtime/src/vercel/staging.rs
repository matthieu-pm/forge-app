//! Transient program files live outside the persisted user workspace. The
//! provider's snapshot may include them, so a replacement VM verifies and
//! clears the private slots before any user operation can address it.
use super::*;
use crate::sandbox::{Cancellation, Staging};
use tokio::time::{Instant, sleep_until, timeout_at};
use uuid::Uuid;

pub(super) const ROOT: &str = "/.forge-native-staging-v1";
pub(super) const INITIALIZE: &str = include_str!("staging-init.sh");

#[async_trait]
impl Staging for VercelSandbox {
    fn path(&self, id: Uuid) -> String {
        format!("{ROOT}/slots/{id}")
    }

    async fn reserve(&self, id: Uuid) -> Result<()> {
        let path = self.path(id);
        self.perform(Access::File, move |op| async move {
            op.successful_command("mkdir", &["-m", "0777", "--", &path])
                .await
        })
        .await
    }

    async fn put(&self, id: Uuid, filename: &str, contents: &str) -> Result<()> {
        let path = self.path(id);
        let bytes = archive(&relative_path(filename)?, contents)?;
        self.perform(Access::File, move |op| async move {
            op.upload(&path, bytes).await
        })
        .await
    }

    async fn release(&self, id: Uuid) -> Result<()> {
        let path = self.path(id);
        let state = self.state.clone();
        let gate = self.operations.clone();
        // This task owns the cleanup even after Directory's caller timeout. It
        // retains only the exact remote session and gate, never its VM owner.
        // If the process exits, activation reconciles the same reserved slot.
        tokio::spawn(async move {
            let deadline = state.expires_at;
            let cleanup = async {
                let mut retry = Duration::from_millis(250);
                loop {
                    state.active()?;
                    let guard = gate.write().await;
                    if let Some(end) = state.quarantined_until() {
                        drop(guard);
                        sleep_until(end).await;
                        continue;
                    }
                    // Even on an otherwise unshared VM, a failed cleanup never
                    // revokes a running sibling or retries an authored command.
                    let operation = Operation {
                        state: state.clone(),
                        cancellation: Some(Cancellation::default()),
                    };
                    let removed = operation
                        .successful_command("rm", &["-r", "-f", "--one-file-system", "--", &path])
                        .await;
                    drop(guard);
                    if removed.is_ok() {
                        return Ok(());
                    }
                    sleep_until(Instant::now() + retry).await;
                    retry = (retry * 2).min(Duration::from_secs(5));
                }
            };
            tokio::select! {
                biased;
                () = state.retired.cancelled() => Err(FAILED),
                result = timeout_at(deadline, cleanup) => result.map_err(|_| FAILED)?,
            }
        })
        .await
        .map_err(|_| FAILED)?
    }
}

impl Operation {
    async fn successful_command(&self, command: &str, args: &[&str]) -> Result<()> {
        let result = self.command(command, args, "/", true).await?;
        if result.exit_code == 0 {
            Ok(())
        } else {
            Err(FAILED)
        }
    }
}
