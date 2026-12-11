//! A supervised JSON-lines RPC child process, ported from
//! `model-broker/process-supervisor.ts`.
//!
//! The child runs in its own process group without a shell. Stopping it sends
//! SIGTERM to the whole group and SIGKILL after a grace period if the child is
//! still alive, so helpers it started do not outlive it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::sync::{mpsc, oneshot};

use super::discovery::{process_environment, sanitized_process_environment};

const DEFAULT_MAX_LINE_BYTES: usize = 1_000_000;
const MAX_INVALID_LINES: u32 = 20;
const STDERR_TAIL: usize = 8_000;

pub type Listener = Arc<dyn Fn(&Value) + Send + Sync>;

#[derive(Clone, Copy, Debug)]
pub struct ProcessOptions {
    pub request_timeout: Duration,
    pub graceful_stop: Duration,
    pub max_line_bytes: usize,
}

impl Default for ProcessOptions {
    fn default() -> Self {
        Self {
            request_timeout: Duration::from_secs(15),
            graceful_stop: Duration::from_secs(2),
            max_line_bytes: DEFAULT_MAX_LINE_BYTES,
        }
    }
}

/// Sends `signal` to the child's process group, or to the child alone if the
/// group is gone, like `terminatePosixProcessTree`.
fn terminate_process_tree(pid: i32, signal: i32) {
    // SAFETY: kill has no memory-safety preconditions.
    unsafe {
        if libc::kill(-pid, signal) != 0 {
            libc::kill(pid, signal);
        }
    }
}

struct RunningChild {
    generation: u64,
    pid: i32,
    stdin: mpsc::UnboundedSender<String>,
    exited: Arc<AtomicBool>,
}

type Pending = oneshot::Sender<Result<Value, String>>;

#[derive(Default)]
struct Inner {
    chatgpt_token: Option<String>,
    child: Option<RunningChild>,
    generation: u64,
    next_id: u64,
    pending: HashMap<u64, Pending>,
    next_listener: u64,
    notifications: Vec<(u64, Listener)>,
    requests: Vec<(u64, Listener)>,
}

impl Inner {
    fn fail_all(&mut self, error: &str) {
        for (_, pending) in self.pending.drain() {
            let _ = pending.send(Err(error.to_string()));
        }
    }
}

pub struct JsonLineProcess {
    executable_path: PathBuf,
    arguments: Vec<String>,
    cwd: PathBuf,
    options: ProcessOptions,
    runtime: tokio::runtime::Handle,
    inner: Arc<Mutex<Inner>>,
}

/// Unsubscribes a listener when called.
pub type Unsubscribe = Box<dyn FnOnce() + Send + Sync>;

impl JsonLineProcess {
    /// Must be called inside a Tokio runtime, which then hosts the child's I/O.
    pub fn new(
        executable_path: PathBuf,
        arguments: Vec<String>,
        cwd: PathBuf,
        options: ProcessOptions,
    ) -> Self {
        Self {
            executable_path,
            arguments,
            cwd,
            options,
            runtime: tokio::runtime::Handle::current(),
            inner: Arc::new(Mutex::new(Inner {
                next_id: 1,
                ..Inner::default()
            })),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().expect("process lock")
    }

    /// Replaces the plan token; a different token restarts the child.
    pub fn set_chatgpt_token(&self, token: &str) -> bool {
        if self.lock().chatgpt_token.as_deref() == Some(token) {
            return false;
        }
        self.stop();
        self.lock().chatgpt_token = Some(token.to_string());
        true
    }

    /// Increments each time a new child is spawned.
    pub fn generation(&self) -> u64 {
        self.lock().generation
    }

    pub fn pid(&self) -> Option<i32> {
        self.lock().child.as_ref().map(|child| child.pid)
    }

    pub fn start(&self) -> Result<(), String> {
        let mut inner = self.lock();
        if inner.child.is_some() {
            return Ok(());
        }
        let mut command = Command::new(&self.executable_path);
        command
            .args(&self.arguments)
            .current_dir(&self.cwd)
            .env_clear()
            .envs(sanitized_process_environment(
                &self.executable_path,
                &process_environment(),
            ))
            .process_group(0)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        if let Some(token) = &inner.chatgpt_token {
            command
                .env("ACCESS_TOKEN", token)
                .env("CODEX_HOME", &self.cwd);
        }
        let _runtime = self.runtime.enter();
        let mut child = command.spawn().map_err(|error| error.to_string())?;
        let pid = child.id().map(|pid| pid as i32).unwrap_or_default();
        inner.generation += 1;
        let generation = inner.generation;
        let (stdin_sender, mut stdin_receiver) = mpsc::unbounded_channel::<String>();
        let exited = Arc::new(AtomicBool::new(false));
        inner.child = Some(RunningChild {
            generation,
            pid,
            stdin: stdin_sender,
            exited: Arc::clone(&exited),
        });
        drop(inner);

        if let Some(mut stdin) = child.stdin.take() {
            self.runtime.spawn(async move {
                while let Some(line) = stdin_receiver.recv().await {
                    if stdin.write_all(line.as_bytes()).await.is_err() {
                        break;
                    }
                }
            });
        }
        let stderr_tail = Arc::new(Mutex::new(String::new()));
        if let Some(mut stderr) = child.stderr.take() {
            let tail = Arc::clone(&stderr_tail);
            self.runtime.spawn(async move {
                let mut chunk = [0u8; 4096];
                while let Ok(read @ 1..) = stderr.read(&mut chunk).await {
                    let mut tail = tail.lock().expect("stderr lock");
                    tail.push_str(&String::from_utf8_lossy(&chunk[..read]));
                    if tail.len() > STDERR_TAIL {
                        let mut cut = tail.len() - STDERR_TAIL;
                        while !tail.is_char_boundary(cut) {
                            cut += 1;
                        }
                        tail.drain(..cut);
                    }
                }
            });
        }
        let reader = child.stdout.take().map(|stdout| {
            let reader = LineReader {
                inner: Arc::downgrade(&self.inner),
                generation,
                max_line_bytes: self.options.max_line_bytes,
                graceful_stop: self.options.graceful_stop,
                runtime: self.runtime.clone(),
                buffer: Vec::new(),
                invalid_lines: 0,
            };
            self.runtime.spawn(reader.run(stdout))
        });
        let inner = Arc::downgrade(&self.inner);
        self.runtime.spawn(async move {
            let status = child.wait().await;
            exited.store(true, Ordering::SeqCst);
            if let Some(reader) = reader {
                let _ = reader.await;
            }
            let Some(inner) = inner.upgrade() else { return };
            let mut inner = inner.lock().expect("process lock");
            if inner.child.as_ref().map(|child| child.generation) != Some(generation) {
                return;
            }
            let detail = if !stderr_tail.lock().expect("stderr lock").is_empty() {
                "The local runtime reported an error.".to_string()
            } else {
                use std::os::unix::process::ExitStatusExt;
                let code = status.ok().and_then(|status| {
                    status
                        .code()
                        .map(|code| code.to_string())
                        .or_else(|| status.signal().map(signal_name))
                });
                format!(
                    "The local runtime exited ({}).",
                    code.unwrap_or_else(|| "unknown".into())
                )
            };
            inner.fail_all(&detail);
            inner.child = None;
        });
        Ok(())
    }

    fn write(&self, message: Value) -> Result<(), String> {
        self.start()?;
        if let Some(child) = &self.lock().child {
            let _ = child.stdin.send(format!("{message}\n"));
        }
        Ok(())
    }

    pub async fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        self.start()?;
        let (sender, receiver) = oneshot::channel();
        let id = {
            let mut inner = self.lock();
            let Some(child) = &inner.child else {
                return Err("The runtime did not start.".into());
            };
            let stdin = child.stdin.clone();
            let id = inner.next_id;
            inner.next_id += 1;
            inner.pending.insert(id, sender);
            let _ = stdin.send(format!(
                "{}\n",
                json!({ "id": id, "method": method, "params": params })
            ));
            id
        };
        match tokio::time::timeout(self.options.request_timeout, receiver).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err("The local runtime was stopped.".into()),
            Err(_) => {
                self.lock().pending.remove(&id);
                Err("The local runtime did not respond in time.".into())
            }
        }
    }

    pub fn notify(&self, method: &str, params: Value) {
        let _ = self.write(json!({ "method": method, "params": params }));
    }

    pub fn respond(&self, id: &Value, result: Value) {
        let _ = self.write(json!({ "id": id, "result": result }));
    }

    pub fn reject(&self, id: &Value, code: i64, message: &str) {
        let _ = self.write(json!({
            "id": id,
            "error": { "code": code, "message": crate::contract::js_truncate(message, 500) },
        }));
    }

    fn add_listener(&self, requests: bool, listener: Listener) -> Unsubscribe {
        let mut inner = self.lock();
        inner.next_listener += 1;
        let key = inner.next_listener;
        if requests {
            inner.requests.push((key, listener));
        } else {
            inner.notifications.push((key, listener));
        }
        let weak = Arc::downgrade(&self.inner);
        Box::new(move || {
            if let Some(inner) = weak.upgrade() {
                let mut inner = inner.lock().expect("process lock");
                inner.requests.retain(|(known, _)| *known != key);
                inner.notifications.retain(|(known, _)| *known != key);
            }
        })
    }

    pub fn subscribe(&self, listener: Listener) -> Unsubscribe {
        self.add_listener(false, listener)
    }

    pub fn subscribe_requests(&self, listener: Listener) -> Unsubscribe {
        self.add_listener(true, listener)
    }

    pub fn stop(&self) {
        stop_inner(&self.inner, &self.runtime, self.options.graceful_stop);
    }

    /// Stops the child for application exit: SIGTERM to the group, then waits
    /// up to the grace period and escalates to SIGKILL before returning, since
    /// a deferred escalation would not run once the host exits.
    pub fn stop_blocking(&self) {
        let child = {
            let mut inner = self.lock();
            let child = inner.child.take();
            if child.is_some() {
                inner.fail_all("The local runtime was stopped.");
            }
            child
        };
        let Some(child) = child else { return };
        drop(child.stdin);
        terminate_process_tree(child.pid, libc::SIGTERM);
        let deadline = Instant::now() + self.options.graceful_stop;
        while !child.exited.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        if !child.exited.load(Ordering::SeqCst) {
            terminate_process_tree(child.pid, libc::SIGKILL);
        }
    }
}

fn stop_inner(inner: &Arc<Mutex<Inner>>, runtime: &tokio::runtime::Handle, grace: Duration) {
    let child = {
        let mut inner = inner.lock().expect("process lock");
        let child = inner.child.take();
        if child.is_some() {
            inner.fail_all("The local runtime was stopped.");
        }
        child
    };
    let Some(child) = child else { return };
    drop(child.stdin);
    terminate_process_tree(child.pid, libc::SIGTERM);
    runtime.spawn(async move {
        tokio::time::sleep(grace).await;
        if !child.exited.load(Ordering::SeqCst) {
            terminate_process_tree(child.pid, libc::SIGKILL);
        }
    });
}

fn signal_name(signal: i32) -> String {
    match signal {
        libc::SIGTERM => "SIGTERM",
        libc::SIGKILL => "SIGKILL",
        libc::SIGINT => "SIGINT",
        libc::SIGHUP => "SIGHUP",
        libc::SIGABRT => "SIGABRT",
        libc::SIGSEGV => "SIGSEGV",
        libc::SIGPIPE => "SIGPIPE",
        _ => return format!("signal {signal}"),
    }
    .to_string()
}

/// Splits stdout into lines and dispatches each message.
struct LineReader {
    inner: Weak<Mutex<Inner>>,
    generation: u64,
    max_line_bytes: usize,
    graceful_stop: Duration,
    runtime: tokio::runtime::Handle,
    buffer: Vec<u8>,
    invalid_lines: u32,
}

impl LineReader {
    async fn run(mut self, mut stdout: tokio::process::ChildStdout) {
        let mut chunk = vec![0u8; 64 * 1024];
        while let Ok(read @ 1..) = stdout.read(&mut chunk).await {
            if !self.receive_chunk(&chunk[..read]) {
                return;
            }
        }
    }

    fn current(&self) -> Option<Arc<Mutex<Inner>>> {
        let inner = self.inner.upgrade()?;
        let current = inner.lock().expect("process lock").generation == self.generation;
        current.then_some(inner)
    }

    fn fail_protocol(&self, message: &str) -> bool {
        if let Some(inner) = self.current() {
            inner.lock().expect("process lock").fail_all(message);
            stop_inner(&inner, &self.runtime, self.graceful_stop);
        }
        false
    }

    fn receive_chunk(&mut self, chunk: &[u8]) -> bool {
        self.buffer.extend_from_slice(chunk);
        if self.buffer.len() > self.max_line_bytes {
            match self.buffer.iter().position(|byte| *byte == b'\n') {
                Some(index) if index <= self.max_line_bytes => {}
                _ => return self.fail_protocol("The local runtime emitted an oversized message."),
            }
        }
        while let Some(index) = self.buffer.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=index).take(index).collect();
            if line.len() > self.max_line_bytes {
                return self.fail_protocol("The local runtime emitted an oversized message.");
            }
            let text = String::from_utf8_lossy(&line);
            if !self.receive(text.strip_suffix('\r').unwrap_or(&text)) {
                return false;
            }
        }
        true
    }

    fn receive(&mut self, line: &str) -> bool {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            self.invalid_lines += 1;
            if self.invalid_lines >= MAX_INVALID_LINES {
                return self.fail_protocol("The local runtime emitted too many invalid messages.");
            }
            return true;
        };
        self.invalid_lines = 0;
        let Some(inner) = self.current() else {
            return false;
        };
        let id = message
            .get("id")
            .filter(|id| id.is_number() || id.is_string());
        let is_request = id.is_some() && message.get("method").is_some_and(Value::is_string);
        if let Some(id) = id.filter(|_| !is_request) {
            let pending = id
                .as_f64()
                .filter(|number| number.fract() == 0.0 && *number >= 0.0)
                .and_then(|number| {
                    inner
                        .lock()
                        .expect("process lock")
                        .pending
                        .remove(&(number as u64))
                });
            if let Some(pending) = pending {
                let result = match message.get("error").filter(|error| error.is_object()) {
                    Some(error) => Err(error
                        .get("message")
                        .and_then(Value::as_str)
                        .map(|message| crate::contract::js_truncate(message, 500))
                        .unwrap_or_else(|| "The local runtime request failed.".into())),
                    None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
                };
                let _ = pending.send(result);
            }
            return true;
        }
        let listeners: Vec<Listener> = {
            let inner = inner.lock().expect("process lock");
            let list = if is_request {
                &inner.requests
            } else {
                &inner.notifications
            };
            list.iter()
                .map(|(_, listener)| Arc::clone(listener))
                .collect()
        };
        for listener in listeners {
            listener(&message);
        }
        true
    }
}
