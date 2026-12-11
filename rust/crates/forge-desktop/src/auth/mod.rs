//! Browser sign-in for the desktop host, ported from
//! `apps/forge/electron/main/desktop-auth.ts` and the `@better-auth/electron`
//! main-process client it configures.
//!
//! The app opens `/auth/desktop` in the system browser with an S256 PKCE
//! challenge. The browser hands back a one-time authorization code through the
//! `com.forge.desktop` callback (or a pasted connection code). The host redeems
//! it at `/api/auth/electron/token`, keeps the session cookie in the Keychain,
//! and adopts only the Better Auth cookies into the webview cookie store.

pub mod cookies;
pub mod http;
pub mod protocol;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use url::Url;

use crate::bridge::{AdoptAuthSessionResult, BridgeError, DesktopAuth, HostWindows};
use crate::events::HostEvent;
use crate::secrets::SecretStore;
use http::{AuthHttp, AuthRequest};
use protocol::{AuthorizationCode, MalformedUri, Transaction};

/// Keys used by Electron's `storagePrefix: "forge"`.
const COOKIE_KEY: &str = "forge.cookie";
const AUTH_ERROR_FALLBACK: &str = "Authentication could not be completed.";

/// Webview cookie access for the application origin.
pub trait RendererCookies: Send + Sync {
    /// Names of the cookies the webview would send to `origin`.
    fn names(&self, origin: &Url) -> Result<Vec<String>, BridgeError>;
    fn remove(&self, origin: &Url, name: &str) -> Result<(), BridgeError>;
    /// Sets a host-only, HTTP-only, `SameSite=Lax` cookie at path `/`.
    fn set(&self, origin: &Url, name: &str, value: &str, secure: bool) -> Result<(), BridgeError>;
}

/// Opens a URL in the system browser.
pub type BrowserOpener = Arc<dyn Fn(&str) -> Result<(), BridgeError> + Send + Sync>;
pub type Clock = Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>;

pub struct AuthEnvironment {
    pub app_origin: String,
    pub scheme: &'static str,
    pub user_agent: String,
    pub http: Arc<dyn AuthHttp>,
    pub secrets: Arc<dyn SecretStore>,
    pub renderer: Arc<dyn RendererCookies>,
    pub windows: Arc<dyn HostWindows>,
    pub open_browser: BrowserOpener,
    pub now: Clock,
}

struct PendingAuthorization {
    return_to: String,
    window_label: String,
}

#[derive(Default)]
struct State {
    /// `globalThis[Symbol.for("better-auth:electron")]`: state → verifier.
    verifiers: HashMap<String, String>,
    pending: Option<PendingAuthorization>,
    /// Used for the session cookie when the Keychain cannot store it, like
    /// Electron's in-memory fallback when `safeStorage` is unavailable.
    volatile_cookie: Option<String>,
}

/// Whether a failed exchange rejects (deep link) or only reports (manual code).
#[derive(Clone, Copy, PartialEq, Eq)]
enum OnError {
    Throw,
    Report,
}

pub struct BrowserAuth {
    environment: AuthEnvironment,
    origin: Url,
    state: Mutex<State>,
    /// Serializes cookie-jar read-modify-write across concurrent requests.
    jar: tokio::sync::Mutex<()>,
}

impl BrowserAuth {
    pub fn new(environment: AuthEnvironment) -> Result<Self, BridgeError> {
        let origin = Url::parse(&environment.app_origin).map_err(BridgeError::native)?;
        Ok(Self {
            environment,
            origin,
            state: Mutex::new(State::default()),
            jar: tokio::sync::Mutex::new(()),
        })
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("auth state lock")
    }

    fn stored_cookie(&self) -> String {
        if let Some(volatile) = self.state().volatile_cookie.clone() {
            return volatile;
        }
        self.environment
            .secrets
            .get(COOKIE_KEY)
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    fn store_cookie(&self, value: &str) {
        let stored = self.environment.secrets.set(COOKIE_KEY, value).is_ok();
        self.state().volatile_cookie = (!stored).then(|| value.to_string());
    }

    /// `authClient.getCookie()`.
    pub fn cookie_header(&self) -> String {
        cookies::cookie_header(
            match self.stored_cookie().as_str() {
                "" => "{}",
                stored => stored,
            },
            (self.environment.now)(),
        )
    }

    /// One request through the Electron client's fetch plugin: stored cookies,
    /// the trusted `electron-origin`, then response cookies merged into the jar.
    /// Non-2xx responses are reported to the focused window like the plugin's
    /// `onError` hook; transport failures reject without a report.
    async fn fetch(
        &self,
        method: &'static str,
        path: &str,
        body: Option<Value>,
    ) -> Result<(u16, Value), BridgeError> {
        let url = self.origin.join(path).map_err(BridgeError::native)?;
        let cookie = self.cookie_header();
        let sign_out = path.ends_with("/sign-out");
        if sign_out {
            self.store_cookie("{}");
        }
        let mut headers = vec![
            ("cookie".to_string(), cookie),
            ("user-agent".into(), self.environment.user_agent.clone()),
            (
                "electron-origin".into(),
                format!("{}:/", self.environment.scheme),
            ),
            ("x-skip-oauth-proxy".into(), "true".into()),
        ];
        if body.is_some() {
            headers.push(("content-type".into(), "application/json".into()));
        }
        let response = self
            .environment
            .http
            .send(AuthRequest {
                method,
                url: url.to_string(),
                headers,
                body: body.map(|body| body.to_string()),
            })
            .await
            .map_err(BridgeError::Native)?;
        let data = serde_json::from_slice::<Value>(&response.body).unwrap_or(Value::Null);
        if !(200..300).contains(&response.status) {
            let message = data
                .get("message")
                .and_then(Value::as_str)
                .map(|message| crate::contract::js_truncate(message, 500))
                .unwrap_or_else(|| AUTH_ERROR_FALLBACK.into());
            self.environment
                .windows
                .send_to_focused(&HostEvent::AuthError { message });
            return Ok((response.status, data));
        }
        if !response.set_cookie.is_empty() && cookies::has_better_auth_cookies(&response.set_cookie)
        {
            let _jar = self.jar.lock().await;
            let previous = self.stored_cookie();
            if let Ok(next) = cookies::merge_set_cookie(
                &response.set_cookie,
                (!previous.is_empty()).then_some(previous.as_str()),
                (self.environment.now)(),
            ) {
                self.store_cookie(&next);
            }
        }
        if sign_out {
            self.store_cookie("{}");
        }
        Ok((response.status, data))
    }

    /// `authenticate`: redeems an authorization code for a session.
    async fn authenticate(&self, token: &str, on_error: OnError) -> Result<(), BridgeError> {
        let AuthorizationCode { identifier, state } = protocol::decode_authorization_code(token)
            .map_err(|MalformedUri| BridgeError::Invalid("URI malformed".into()))?;
        let verifier = state.as_ref().and_then(|state| {
            let mut guard = self.state();
            guard.verifiers.remove(state)
        });
        let (Some(state), Some(verifier)) = (state, verifier) else {
            return Err(BridgeError::Invalid("Code verifier not found.".into()));
        };
        let mut body = serde_json::Map::new();
        if let Some(identifier) = identifier {
            body.insert("token".into(), identifier);
        }
        body.insert("state".into(), json!(state));
        body.insert("code_verifier".into(), json!(verifier));
        let (status, data) = self
            .fetch(
                "POST",
                "/api/auth/electron/token",
                Some(Value::Object(body)),
            )
            .await?;
        if !(200..300).contains(&status) {
            return match on_error {
                OnError::Throw => Err(BridgeError::Native(AUTH_ERROR_FALLBACK.into())),
                OnError::Report => Ok(()),
            };
        }
        if data.get("user").is_some_and(|user| !user.is_null()) {
            self.notify_authorization_window(&HostEvent::AuthReady);
        }
        Ok(())
    }

    /// `getAuthorizationWindow`: the initiating window while it exists, else
    /// the focused one.
    fn notify_authorization_window(&self, event: &HostEvent) {
        let label = self
            .state()
            .pending
            .as_ref()
            .map(|pending| pending.window_label.clone());
        match label {
            Some(label) if self.environment.windows.has_window(&label) => {
                self.environment.windows.emit_to(&label, event)
            }
            _ => self.environment.windows.send_to_focused(event),
        }
    }

    pub fn is_callback(&self, link: &str) -> bool {
        protocol::callback_token(link, self.environment.scheme).is_some()
    }

    /// Handles `RunEvent::Opened` URLs. Returns whether the URL was an
    /// authorization callback for this host's scheme.
    pub async fn handle_callback(&self, link: &str) -> bool {
        let Some(token) = protocol::callback_token(link, self.environment.scheme) else {
            return false;
        };
        let _ = self.authenticate(&token, OnError::Throw).await;
        true
    }

    /// `replaceRendererAuthCookies`: replaces only Better Auth cookies.
    fn replace_renderer_cookies(&self, cookie_header: &str) -> Result<usize, BridgeError> {
        let renderer = &self.environment.renderer;
        let origin = Url::parse(&format!("{}/", self.origin.origin().ascii_serialization()))
            .map_err(BridgeError::native)?;
        for name in renderer.names(&origin)? {
            if cookies::is_renderer_auth_cookie(&name) {
                renderer.remove(&origin, &name)?;
            }
        }
        let adopted = cookies::renderer_auth_cookies(cookie_header);
        let secure = origin.scheme() == "https";
        for (name, value) in &adopted {
            renderer.set(&origin, name, value, secure)?;
        }
        // Off the main thread Tauri queues cookie writes; reading back waits
        // for them, so the renderer never navigates ahead of its session.
        renderer.names(&origin)?;
        Ok(adopted.len())
    }

    /// Startup restoration: adopts the stored session into the webview before
    /// the first page loads. Needs no network, so it also works offline.
    pub fn restore(&self) -> Result<bool, BridgeError> {
        let header = self.cookie_header();
        if header.is_empty() {
            return Ok(false);
        }
        Ok(self.replace_renderer_cookies(&header)? > 0)
    }
}

#[async_trait]
impl DesktopAuth for BrowserAuth {
    fn supported(&self) -> bool {
        true
    }

    async fn begin(
        &self,
        window_label: &str,
        return_to: Option<String>,
    ) -> Result<(), BridgeError> {
        let transaction = Transaction::generate();
        {
            let mut state = self.state();
            state.verifiers.clear();
            state.pending = Some(PendingAuthorization {
                return_to: return_to.unwrap_or_else(|| "/".into()),
                window_label: window_label.to_string(),
            });
            state
                .verifiers
                .insert(transaction.state.clone(), transaction.verifier.clone());
        }
        let opened = protocol::authorization_url(
            &self.environment.app_origin,
            self.environment.scheme,
            &transaction.state,
            &transaction.challenge,
        )
        .map_err(BridgeError::native)
        .and_then(|url| (self.environment.open_browser)(url.as_str()));
        if opened.is_err() {
            self.state().pending = None;
        }
        opened
    }

    async fn complete(&self, token: String) -> Result<(), BridgeError> {
        self.authenticate(&token, OnError::Report).await
    }

    async fn adopt(&self, window_label: &str) -> Result<AdoptAuthSessionResult, BridgeError> {
        let (status, data) = self.fetch("GET", "/api/auth/get-session", None).await?;
        let has_session = data
            .get("session")
            .is_some_and(|session| !session.is_null() && session != &Value::Bool(false));
        if !(200..300).contains(&status) || !has_session {
            return Err(BridgeError::Invalid(
                "The desktop authentication session is not valid.".into(),
            ));
        }
        if self.replace_renderer_cookies(&self.cookie_header())? == 0 {
            return Err(BridgeError::Invalid(
                "Forge did not receive an authentication session.".into(),
            ));
        }
        let mut state = self.state();
        let return_to = match state.pending.take() {
            Some(pending) if pending.window_label == window_label => pending.return_to,
            _ => "/".into(),
        };
        Ok(AdoptAuthSessionResult { return_to })
    }

    async fn sign_out(&self) -> Result<(), BridgeError> {
        // Local removal must succeed when the server is offline or the renderer
        // already revoked the shared session.
        let _ = self
            .fetch("POST", "/api/auth/sign-out", Some(json!({})))
            .await;
        self.state().pending = None;
        self.replace_renderer_cookies("").map(|_| ())
    }
}
