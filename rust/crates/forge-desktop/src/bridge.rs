//! The native half of `window.forgeDesktop`: one Tauri command per bridge
//! method, ported from `apps/forge/electron/main/host-bridge.ts`.
//!
//! Every command checks that it was invoked from a Forge window showing the
//! trusted application origin, then validates its input with [`crate::contract`]
//! before any native effect runs. Tauri's ACL already refuses IPC from other
//! origins; the in-command check keeps the guarantee if capabilities drift.

use std::sync::Arc;

use async_trait::async_trait;
use serde::{Serialize, Serializer};
use serde_json::Value;
use tauri::{Runtime, State, Webview};

use crate::contract::{
    self, Notification, ResolveLocalRuntimeApproval, ResolveLocalRuntimeToolCall,
};
use crate::contract::{StartLocalRuntimeRun, ThemeSource};
use crate::events::HostEvent;
use crate::navigation::is_app_origin;

/// Prefix for every window the host creates; capabilities match `forge-*`.
pub const WINDOW_LABEL_PREFIX: &str = "forge-";

#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Untrusted(String),
    #[error("{0}")]
    Unavailable(String),
    #[error("{0}")]
    Native(String),
}

impl BridgeError {
    pub fn native(error: impl std::fmt::Display) -> Self {
        Self::Native(error.to_string())
    }
}

/// The renderer receives the message string; the JS bridge wraps it in `Error`.
impl Serialize for BridgeError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

/// Native effects with no window affinity.
pub trait NativeEffects: Send + Sync {
    fn copy_text(&self, text: &str) -> Result<(), BridgeError>;
    fn open_external(&self, url: &str) -> Result<(), BridgeError>;
    fn set_unread_count(&self, count: i64) -> Result<(), BridgeError>;
    fn set_theme_source(&self, source: ThemeSource) -> Result<(), BridgeError>;
    fn show_notification(&self, notification: Notification) -> Result<(), BridgeError>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomChange {
    Reset,
    In,
    Out,
}

/// Window ownership and event delivery, the Tauri counterpart of `WindowManager`.
pub trait HostWindows: Send + Sync {
    fn open(&self, route: &str) -> Result<(), BridgeError>;
    /// Loads `route` in the focused window, creating one when none exists.
    fn navigate(&self, route: &str) -> Result<(), BridgeError>;
    fn focus_or_create(&self) -> Result<(), BridgeError>;
    fn has_windows(&self) -> bool;
    fn has_window(&self, label: &str) -> bool;
    fn emit_to(&self, label: &str, event: &HostEvent);
    fn broadcast(&self, event: &HostEvent);
    fn broadcast_except(&self, event: &HostEvent, label: &str);
    fn send_to_focused(&self, event: &HostEvent);
    fn close_focused(&self);
    fn reload_focused(&self);
    fn zoom_focused(&self, change: ZoomChange);
    fn toggle_devtools_focused(&self);
    fn focused_url(&self) -> Option<url::Url>;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct AdoptAuthSessionResult {
    #[serde(rename = "returnTo")]
    pub return_to: String,
}

/// Browser sign-in exchange and session adoption ([`crate::auth::BrowserAuth`]).
#[async_trait]
pub trait DesktopAuth: Send + Sync {
    fn supported(&self) -> bool;
    async fn begin(&self, window_label: &str, return_to: Option<String>)
    -> Result<(), BridgeError>;
    async fn complete(&self, token: String) -> Result<(), BridgeError>;
    async fn adopt(&self, window_label: &str) -> Result<AdoptAuthSessionResult, BridgeError>;
    /// Must succeed locally even when the server is unreachable.
    async fn sign_out(&self) -> Result<(), BridgeError>;
}

/// Delivers `local-agent-event` messages to the window that started a run.
pub type LocalAgentSink = Arc<dyn Fn(Value) + Send + Sync>;

/// Local Codex discovery and process supervision ([`crate::codex::broker::CodexBroker`]).
#[async_trait]
pub trait LocalRuntimes: Send + Sync {
    fn supported(&self) -> bool;
    async fn list(&self) -> Result<Vec<Value>, BridgeError>;
    async fn start_login(&self, runtime_id: &'static str) -> Result<Value, BridgeError>;
    async fn start_run(
        &self,
        input: StartLocalRuntimeRun,
        sink: LocalAgentSink,
    ) -> Result<Value, BridgeError>;
    async fn cancel(&self, run_id: String) -> Result<(), BridgeError>;
    async fn resolve_approval(&self, input: ResolveLocalRuntimeApproval)
    -> Result<(), BridgeError>;
    async fn resolve_tool_call(
        &self,
        input: ResolveLocalRuntimeToolCall,
    ) -> Result<(), BridgeError>;
    fn stop(&self);
}

/// Update checks and installation. Implemented in milestone 4e.
pub trait Updates: Send + Sync {
    fn supported(&self) -> bool;
    fn check(&self);
}

const AUTH_UNAVAILABLE: &str =
    "Browser authentication is not available in this Forge desktop build.";
const LOCAL_RUNTIMES_UNAVAILABLE: &str =
    "Local agent subscriptions are not available in this Forge desktop build.";

/// A host without browser sign-in: it does not advertise `browser-auth`, so the
/// renderer keeps its ordinary in-window sign-in.
pub struct UnavailableAuth;

#[async_trait]
impl DesktopAuth for UnavailableAuth {
    fn supported(&self) -> bool {
        false
    }
    async fn begin(&self, _: &str, _: Option<String>) -> Result<(), BridgeError> {
        Err(BridgeError::Unavailable(AUTH_UNAVAILABLE.into()))
    }
    async fn complete(&self, _: String) -> Result<(), BridgeError> {
        Err(BridgeError::Unavailable(AUTH_UNAVAILABLE.into()))
    }
    async fn adopt(&self, _: &str) -> Result<AdoptAuthSessionResult, BridgeError> {
        Err(BridgeError::Unavailable(AUTH_UNAVAILABLE.into()))
    }
    async fn sign_out(&self) -> Result<(), BridgeError> {
        Ok(())
    }
}

/// A host without local runtimes, like the browser host.
pub struct UnavailableLocalRuntimes;

#[async_trait]
impl LocalRuntimes for UnavailableLocalRuntimes {
    fn supported(&self) -> bool {
        false
    }
    async fn list(&self) -> Result<Vec<Value>, BridgeError> {
        Ok(Vec::new())
    }
    async fn start_login(&self, _: &'static str) -> Result<Value, BridgeError> {
        Err(BridgeError::Unavailable(LOCAL_RUNTIMES_UNAVAILABLE.into()))
    }
    async fn start_run(
        &self,
        _: StartLocalRuntimeRun,
        _: LocalAgentSink,
    ) -> Result<Value, BridgeError> {
        Err(BridgeError::Unavailable(LOCAL_RUNTIMES_UNAVAILABLE.into()))
    }
    async fn cancel(&self, _: String) -> Result<(), BridgeError> {
        Ok(())
    }
    async fn resolve_approval(&self, _: ResolveLocalRuntimeApproval) -> Result<(), BridgeError> {
        Err(BridgeError::Unavailable(LOCAL_RUNTIMES_UNAVAILABLE.into()))
    }
    async fn resolve_tool_call(&self, _: ResolveLocalRuntimeToolCall) -> Result<(), BridgeError> {
        Err(BridgeError::Unavailable(LOCAL_RUNTIMES_UNAVAILABLE.into()))
    }
    fn stop(&self) {}
}

/// Milestone 4c placeholder: like an unconfigured Electron build, checks do nothing.
pub struct NoUpdates;

impl Updates for NoUpdates {
    fn supported(&self) -> bool {
        false
    }
    fn check(&self) {}
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostRuntime {
    pub platform: &'static str,
    pub host_version: Option<String>,
    pub capabilities: Vec<&'static str>,
}

/// Shared state behind every command.
pub struct Bridge {
    pub app_origin: String,
    pub host_version: String,
    pub effects: Arc<dyn NativeEffects>,
    pub windows: Arc<dyn HostWindows>,
    pub auth: Arc<dyn DesktopAuth>,
    pub runtimes: Arc<dyn LocalRuntimes>,
    pub updates: Arc<dyn Updates>,
}

impl Bridge {
    /// Capabilities in Electron's order, advertising only what this build implements.
    pub fn capabilities(&self) -> Vec<&'static str> {
        [
            ("browser-auth", self.auth.supported()),
            ("deep-links", true),
            ("dock-badge", true),
            ("multi-window", true),
            ("local-agent-runtimes", self.runtimes.supported()),
            ("native-notifications", true),
            ("updates", self.updates.supported()),
        ]
        .into_iter()
        .filter_map(|(name, enabled)| enabled.then_some(name))
        .collect()
    }

    pub fn runtime(&self) -> HostRuntime {
        HostRuntime {
            platform: if cfg!(windows) { "windows" } else { "macos" },
            host_version: Some(self.host_version.clone()),
            capabilities: self.capabilities(),
        }
    }

    /// Electron's `assertTrustedSender`: a Forge window on the exact origin.
    /// Tauri only injects the bridge into the main frame, and the ACL compares
    /// the IPC request's own origin, so subframes cannot reach these commands.
    pub fn trusted_label<R: Runtime>(&self, webview: &Webview<R>) -> Result<String, BridgeError> {
        let label = webview.label();
        if !label.starts_with(WINDOW_LABEL_PREFIX) {
            return Err(BridgeError::Untrusted(
                "Desktop bridge calls are limited to Forge windows.".into(),
            ));
        }
        let url = webview.url().map_err(|_| {
            BridgeError::Untrusted("Desktop bridge call came from an invalid origin.".into())
        })?;
        if !is_app_origin(&url, &self.app_origin) {
            return Err(BridgeError::Untrusted(
                "Desktop bridge call came from an untrusted origin.".into(),
            ));
        }
        Ok(label.to_string())
    }
}

fn input(value: Option<Value>) -> Value {
    value.unwrap_or(Value::Null)
}

/// Command handlers. Names equal [`crate::command_names::COMMANDS`].
pub mod commands {
    use super::*;

    #[tauri::command]
    pub fn forge_get_runtime<R: Runtime>(
        webview: Webview<R>,
        bridge: State<'_, Bridge>,
    ) -> Result<HostRuntime, BridgeError> {
        bridge.trusted_label(&webview)?;
        Ok(bridge.runtime())
    }

    #[tauri::command]
    pub fn forge_copy_text<R: Runtime>(
        webview: Webview<R>,
        bridge: State<'_, Bridge>,
        input: Option<Value>,
    ) -> Result<(), BridgeError> {
        bridge.trusted_label(&webview)?;
        bridge
            .effects
            .copy_text(&contract::clipboard_text(&super::input(input))?)
    }

    #[tauri::command]
    pub fn forge_open_external<R: Runtime>(
        webview: Webview<R>,
        bridge: State<'_, Bridge>,
        input: Option<Value>,
    ) -> Result<(), BridgeError> {
        bridge.trusted_label(&webview)?;
        bridge
            .effects
            .open_external(&contract::external_url(&super::input(input))?)
    }

    #[tauri::command]
    pub fn forge_set_unread_count<R: Runtime>(
        webview: Webview<R>,
        bridge: State<'_, Bridge>,
        input: Option<Value>,
    ) -> Result<(), BridgeError> {
        bridge.trusted_label(&webview)?;
        bridge
            .effects
            .set_unread_count(contract::unread_count(&super::input(input))?)
    }

    #[tauri::command]
    pub fn forge_set_theme_source<R: Runtime>(
        webview: Webview<R>,
        bridge: State<'_, Bridge>,
        input: Option<Value>,
    ) -> Result<(), BridgeError> {
        bridge.trusted_label(&webview)?;
        bridge
            .effects
            .set_theme_source(contract::theme_source(&super::input(input))?)
    }

    #[tauri::command]
    pub fn forge_show_notification<R: Runtime>(
        webview: Webview<R>,
        bridge: State<'_, Bridge>,
        input: Option<Value>,
    ) -> Result<(), BridgeError> {
        bridge.trusted_label(&webview)?;
        bridge
            .effects
            .show_notification(contract::notification(&super::input(input))?)
    }

    #[tauri::command]
    pub fn forge_open_window<R: Runtime>(
        webview: Webview<R>,
        bridge: State<'_, Bridge>,
        input: Option<Value>,
    ) -> Result<(), BridgeError> {
        bridge.trusted_label(&webview)?;
        bridge
            .windows
            .open(&contract::route_path(&super::input(input))?)
    }

    #[tauri::command]
    pub async fn forge_begin_auth<R: Runtime>(
        webview: Webview<R>,
        bridge: State<'_, Bridge>,
        input: Option<Value>,
    ) -> Result<(), BridgeError> {
        let label = bridge.trusted_label(&webview)?;
        let request = contract::begin_auth(&super::input(input))?;
        bridge.auth.begin(&label, request.return_to).await
    }

    #[tauri::command]
    pub async fn forge_complete_auth<R: Runtime>(
        webview: Webview<R>,
        bridge: State<'_, Bridge>,
        input: Option<Value>,
    ) -> Result<(), BridgeError> {
        bridge.trusted_label(&webview)?;
        let token = contract::complete_auth(&super::input(input))?;
        bridge.auth.complete(token).await
    }

    #[tauri::command]
    pub async fn forge_adopt_auth_session<R: Runtime>(
        webview: Webview<R>,
        bridge: State<'_, Bridge>,
    ) -> Result<AdoptAuthSessionResult, BridgeError> {
        let label = bridge.trusted_label(&webview)?;
        let result = bridge.auth.adopt(&label).await?;
        bridge.windows.broadcast_except(
            &HostEvent::AuthSessionAdopted {
                return_to: "/".into(),
            },
            &label,
        );
        Ok(result)
    }

    #[tauri::command]
    pub async fn forge_sign_out<R: Runtime>(
        webview: Webview<R>,
        bridge: State<'_, Bridge>,
    ) -> Result<(), BridgeError> {
        bridge.trusted_label(&webview)?;
        bridge.auth.sign_out().await?;
        bridge.windows.broadcast(&HostEvent::AuthSignedOut);
        Ok(())
    }

    #[tauri::command]
    pub async fn forge_list_local_runtimes<R: Runtime>(
        webview: Webview<R>,
        bridge: State<'_, Bridge>,
    ) -> Result<Vec<Value>, BridgeError> {
        bridge.trusted_label(&webview)?;
        bridge.runtimes.list().await
    }

    #[tauri::command]
    pub async fn forge_start_local_runtime_login<R: Runtime>(
        webview: Webview<R>,
        bridge: State<'_, Bridge>,
        input: Option<Value>,
    ) -> Result<Value, BridgeError> {
        bridge.trusted_label(&webview)?;
        let runtime_id = contract::local_runtime_id(&super::input(input))?;
        bridge.runtimes.start_login(runtime_id).await
    }

    #[tauri::command]
    pub async fn forge_start_local_runtime_run<R: Runtime>(
        webview: Webview<R>,
        bridge: State<'_, Bridge>,
        input: Option<Value>,
    ) -> Result<Value, BridgeError> {
        let label = bridge.trusted_label(&webview)?;
        let request = contract::start_local_runtime_run(&super::input(input))?;
        let windows = Arc::clone(&bridge.windows);
        let sink: LocalAgentSink = Arc::new(move |message| {
            windows.emit_to(&label, &HostEvent::LocalAgentEvent { message });
        });
        bridge.runtimes.start_run(request, sink).await
    }

    #[tauri::command]
    pub async fn forge_cancel_local_runtime_run<R: Runtime>(
        webview: Webview<R>,
        bridge: State<'_, Bridge>,
        input: Option<Value>,
    ) -> Result<(), BridgeError> {
        bridge.trusted_label(&webview)?;
        let run_id = contract::run_id(&super::input(input))?;
        bridge.runtimes.cancel(run_id).await
    }

    #[tauri::command]
    pub async fn forge_resolve_local_runtime_approval<R: Runtime>(
        webview: Webview<R>,
        bridge: State<'_, Bridge>,
        input: Option<Value>,
    ) -> Result<(), BridgeError> {
        bridge.trusted_label(&webview)?;
        let request = contract::resolve_local_runtime_approval(&super::input(input))?;
        bridge.runtimes.resolve_approval(request).await
    }

    #[tauri::command]
    pub async fn forge_resolve_local_runtime_tool_call<R: Runtime>(
        webview: Webview<R>,
        bridge: State<'_, Bridge>,
        input: Option<Value>,
    ) -> Result<(), BridgeError> {
        bridge.trusted_label(&webview)?;
        let request = contract::resolve_local_runtime_tool_call(&super::input(input))?;
        bridge.runtimes.resolve_tool_call(request).await
    }
}

/// Registers every bridge command; shared by the app and the IPC tests.
#[macro_export]
macro_rules! forge_command_handler {
    () => {
        tauri::generate_handler![
            $crate::bridge::commands::forge_get_runtime,
            $crate::bridge::commands::forge_copy_text,
            $crate::bridge::commands::forge_open_external,
            $crate::bridge::commands::forge_set_unread_count,
            $crate::bridge::commands::forge_set_theme_source,
            $crate::bridge::commands::forge_show_notification,
            $crate::bridge::commands::forge_open_window,
            $crate::bridge::commands::forge_begin_auth,
            $crate::bridge::commands::forge_complete_auth,
            $crate::bridge::commands::forge_adopt_auth_session,
            $crate::bridge::commands::forge_sign_out,
            $crate::bridge::commands::forge_list_local_runtimes,
            $crate::bridge::commands::forge_start_local_runtime_login,
            $crate::bridge::commands::forge_start_local_runtime_run,
            $crate::bridge::commands::forge_cancel_local_runtime_run,
            $crate::bridge::commands::forge_resolve_local_runtime_approval,
            $crate::bridge::commands::forge_resolve_local_runtime_tool_call,
        ]
    };
}
