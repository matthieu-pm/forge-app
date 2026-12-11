//! The sign-in exchange against a fake server that follows the Rust
//! `/api/auth/electron/*` rules: single-use tickets, the padded S256 check and
//! signed `better-auth` session cookies.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};
use url::Url;

use super::http::{AuthHttp, AuthRequest, AuthResponse};
use super::*;
use crate::bridge::{DesktopAuth, HostWindows, ZoomChange};
use crate::secrets::MemorySecrets;

const ORIGIN: &str = "https://forge.example";
const SECRET: &str = "test-secret-with-enough-entropy";
pub(crate) const SESSION_COOKIE: &str = "__Secure-better-auth.session_token";

#[derive(Clone, Debug)]
struct Recorded {
    method: &'static str,
    url: String,
    headers: HashMap<String, String>,
    body: Option<Value>,
}

/// Follows `forge-server/src/desktop_auth.rs` and the session endpoints.
#[derive(Default)]
pub(crate) struct FakeServer {
    pub(crate) offline: AtomicBool,
    next: AtomicU32,
    /// identifier → (state, code_challenge)
    tickets: Mutex<HashMap<String, (String, String)>>,
    sessions: Mutex<HashSet<String>>,
    requests: Mutex<Vec<Recorded>>,
}

impl FakeServer {
    /// What `/auth/desktop` hands the browser after sign-in.
    pub(crate) fn issue(&self, state: &str, challenge: &str) -> String {
        let identifier = format!("ticket-{}", self.next.fetch_add(1, Ordering::SeqCst));
        self.tickets
            .lock()
            .unwrap()
            .insert(identifier.clone(), (state.into(), challenge.into()));
        URL_SAFE_NO_PAD.encode(json!({ "identifier": identifier, "state": state }).to_string())
    }

    fn requests(&self) -> Vec<Recorded> {
        self.requests.lock().unwrap().clone()
    }

    fn session(&self, cookie: &str) -> Option<String> {
        let token = forge_identity::session_token_from_cookies(cookie, true, SECRET).ok()?;
        self.sessions
            .lock()
            .unwrap()
            .contains(&token)
            .then_some(token)
    }

    fn respond(status: u16, set_cookie: Vec<String>, body: Value) -> AuthResponse {
        AuthResponse {
            status,
            set_cookie,
            body: body.to_string().into_bytes(),
        }
    }

    fn redeem(&self, body: &Value) -> AuthResponse {
        let text = |key: &str| body.get(key).and_then(Value::as_str).unwrap_or_default();
        let ticket = self.tickets.lock().unwrap().remove(text("token"));
        let verified = ticket.is_some_and(|(state, challenge)| {
            let expected = URL_SAFE_NO_PAD.decode(challenge.trim_end_matches('='));
            let actual =
                URL_SAFE_NO_PAD.decode(forge_identity::pkce_challenge(text("code_verifier")));
            state == text("state") && expected.is_ok() && expected.ok() == actual.ok()
        });
        if !verified {
            return Self::respond(
                400,
                Vec::new(),
                json!({
                    "code": "INVALID_CODE_VERIFIER",
                    "message": "The desktop authorization could not be verified.",
                }),
            );
        }
        let token = format!("session-{}", self.next.fetch_add(1, Ordering::SeqCst));
        self.sessions.lock().unwrap().insert(token.clone());
        let signed = forge_identity::sign_session_token(&token, SECRET).unwrap();
        Self::respond(
            200,
            vec![format!(
                "{SESSION_COOKIE}={signed}; Path=/; HttpOnly; SameSite=Lax; Secure; Max-Age=604800"
            )],
            json!({ "token": token, "user": { "id": "user-1" } }),
        )
    }
}

#[async_trait]
impl AuthHttp for FakeServer {
    async fn send(&self, request: AuthRequest) -> Result<AuthResponse, String> {
        let headers: HashMap<String, String> = request.headers.iter().cloned().collect();
        let body = request
            .body
            .as_deref()
            .map(|body| serde_json::from_str::<Value>(body).unwrap());
        self.requests.lock().unwrap().push(Recorded {
            method: request.method,
            url: request.url.clone(),
            headers: headers.clone(),
            body: body.clone(),
        });
        if self.offline.load(Ordering::SeqCst) {
            return Err("fetch failed".into());
        }
        if headers.get("electron-origin").map(String::as_str) != Some("com.forge.desktop:/") {
            return Ok(Self::respond(
                403,
                Vec::new(),
                json!({ "code": "INVALID_ORIGIN" }),
            ));
        }
        let cookie = headers.get("cookie").cloned().unwrap_or_default();
        let path = Url::parse(&request.url).unwrap().path().to_string();
        Ok(match (request.method, path.as_str()) {
            ("POST", "/api/auth/electron/token") => self.redeem(&body.unwrap_or_default()),
            ("GET", "/api/auth/get-session") => match self.session(&cookie) {
                Some(token) => Self::respond(
                    200,
                    Vec::new(),
                    json!({ "session": { "token": token }, "user": { "id": "user-1" } }),
                ),
                None => Self::respond(200, Vec::new(), Value::Null),
            },
            ("POST", "/api/auth/sign-out") => {
                if let Some(token) = self.session(&cookie) {
                    self.sessions.lock().unwrap().remove(&token);
                }
                Self::respond(
                    200,
                    vec![format!(
                        "{SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0; Secure"
                    )],
                    json!({ "success": true }),
                )
            }
            _ => Self::respond(404, Vec::new(), json!({ "message": "Not found" })),
        })
    }
}

/// The webview cookie store for the application origin.
#[derive(Default)]
pub(crate) struct FakeRenderer(Mutex<BTreeMap<String, (String, bool)>>);

impl FakeRenderer {
    pub(crate) fn cookies(&self) -> BTreeMap<String, (String, bool)> {
        self.0.lock().unwrap().clone()
    }
}

impl RendererCookies for FakeRenderer {
    fn names(&self, origin: &Url) -> Result<Vec<String>, BridgeError> {
        assert_eq!(origin.as_str(), "https://forge.example/");
        Ok(self.0.lock().unwrap().keys().cloned().collect())
    }
    fn remove(&self, _: &Url, name: &str) -> Result<(), BridgeError> {
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
    fn set(&self, _: &Url, name: &str, value: &str, secure: bool) -> Result<(), BridgeError> {
        self.0
            .lock()
            .unwrap()
            .insert(name.into(), (value.into(), secure));
        Ok(())
    }
}

/// Records where events went: a window label, `focused` or `*`.
#[derive(Default)]
struct FakeWindows {
    labels: Mutex<Vec<String>>,
    events: Mutex<Vec<(String, HostEvent)>>,
}

impl FakeWindows {
    fn with(labels: &[&str]) -> Arc<Self> {
        let windows = Self::default();
        *windows.labels.lock().unwrap() = labels.iter().map(|label| label.to_string()).collect();
        Arc::new(windows)
    }
    fn events(&self) -> Vec<(String, HostEvent)> {
        std::mem::take(&mut *self.events.lock().unwrap())
    }
    fn record(&self, target: &str, event: &HostEvent) {
        self.events
            .lock()
            .unwrap()
            .push((target.into(), event.clone()));
    }
}

impl HostWindows for FakeWindows {
    fn open(&self, _: &str) -> Result<(), BridgeError> {
        Ok(())
    }
    fn navigate(&self, _: &str) -> Result<(), BridgeError> {
        Ok(())
    }
    fn focus_or_create(&self) -> Result<(), BridgeError> {
        Ok(())
    }
    fn has_windows(&self) -> bool {
        !self.labels.lock().unwrap().is_empty()
    }
    fn has_window(&self, label: &str) -> bool {
        self.labels
            .lock()
            .unwrap()
            .iter()
            .any(|known| known == label)
    }
    fn emit_to(&self, label: &str, event: &HostEvent) {
        self.record(label, event);
    }
    fn broadcast(&self, event: &HostEvent) {
        self.record("*", event);
    }
    fn broadcast_except(&self, event: &HostEvent, _: &str) {
        self.record("*", event);
    }
    fn send_to_focused(&self, event: &HostEvent) {
        self.record("focused", event);
    }
    fn close_focused(&self) {}
    fn reload_focused(&self) {}
    fn zoom_focused(&self, _: ZoomChange) {}
    fn toggle_devtools_focused(&self) {}
    fn focused_url(&self) -> Option<Url> {
        None
    }
}

struct Fixture {
    server: Arc<FakeServer>,
    secrets: Arc<MemorySecrets>,
    renderer: Arc<FakeRenderer>,
    windows: Arc<FakeWindows>,
    opened: Arc<Mutex<Vec<String>>>,
    browser_available: Arc<AtomicBool>,
    now: Arc<Mutex<DateTime<Utc>>>,
    auth: BrowserAuth,
}

impl Fixture {
    fn new() -> Self {
        Self::sharing(
            Arc::new(FakeServer::default()),
            Arc::new(MemorySecrets::default()),
        )
    }

    /// A host process over existing server and Keychain state, as after a restart.
    fn sharing(server: Arc<FakeServer>, secrets: Arc<MemorySecrets>) -> Self {
        let renderer = Arc::new(FakeRenderer::default());
        renderer
            .set(&Url::parse(ORIGIN).unwrap(), "theme", "dark", true)
            .unwrap();
        let windows = FakeWindows::with(&["forge-1", "forge-2"]);
        let opened = Arc::new(Mutex::new(Vec::new()));
        let browser_available = Arc::new(AtomicBool::new(true));
        let now = Arc::new(Mutex::new(
            DateTime::parse_from_rfc3339("2026-12-11T00:00:00Z")
                .unwrap()
                .with_timezone(&Utc),
        ));
        let (opened_sink, available, clock) = (
            Arc::clone(&opened),
            Arc::clone(&browser_available),
            Arc::clone(&now),
        );
        let auth = BrowserAuth::new(AuthEnvironment {
            app_origin: ORIGIN.into(),
            scheme: protocol::DESKTOP_AUTH_SCHEME,
            user_agent: crate::host_user_agent("0.1.0"),
            http: server.clone(),
            secrets: secrets.clone(),
            renderer: renderer.clone(),
            windows: windows.clone(),
            open_browser: Arc::new(move |url: &str| {
                if !available.load(Ordering::SeqCst) {
                    return Err(BridgeError::Native("No browser.".into()));
                }
                opened_sink.lock().unwrap().push(url.to_string());
                Ok(())
            }),
            now: Arc::new(move || *clock.lock().unwrap()),
        })
        .unwrap();
        Self {
            server,
            secrets,
            renderer,
            windows,
            opened,
            browser_available,
            now,
            auth,
        }
    }

    /// Plays the browser: reads the opened page's PKCE parameters and returns
    /// the authorization code `/auth/desktop` would hand back.
    fn browser_signs_in(&self) -> String {
        let opened = self.opened.lock().unwrap().last().cloned().unwrap();
        let url = Url::parse(&opened).unwrap();
        let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
        self.server.issue(&query["state"], &query["code_challenge"])
    }

    fn session_cookie(&self) -> Option<(String, bool)> {
        self.renderer.cookies().get(SESSION_COOKIE).cloned()
    }

    fn jar(&self) -> Value {
        serde_json::from_str(&self.secrets.get("forge.cookie").unwrap().unwrap()).unwrap()
    }
}

#[tokio::test]
async fn signs_in_through_the_callback_and_adopts_only_better_auth_cookies() {
    let fixture = Fixture::new();
    fixture
        .auth
        .begin("forge-2", Some("/inbox".into()))
        .await
        .unwrap();

    let opened = Url::parse(&fixture.opened.lock().unwrap()[0]).unwrap();
    assert_eq!(opened.path(), "/auth/desktop");
    let query: Vec<(String, String)> = opened.query_pairs().into_owned().collect();
    let keys: Vec<&str> = query.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "callback_protocol",
            "client_id",
            "code_challenge",
            "code_challenge_method",
            "state"
        ]
    );
    assert_eq!(query[0].1, "com.forge.desktop");
    assert_eq!(query[1].1, "electron");
    assert_eq!(query[3].1, "S256");

    let code = fixture.browser_signs_in();
    let link = format!("com.forge.desktop://auth/callback#token={code}");
    assert!(fixture.auth.is_callback(&link));
    assert!(fixture.auth.handle_callback(&link).await);

    let redeem = fixture.server.requests().pop().unwrap();
    assert_eq!(redeem.method, "POST");
    assert_eq!(redeem.url, "https://forge.example/api/auth/electron/token");
    assert_eq!(redeem.headers["electron-origin"], "com.forge.desktop:/");
    assert_eq!(redeem.headers["x-skip-oauth-proxy"], "true");
    assert!(redeem.headers["user-agent"].ends_with("Forge-Desktop/0.1.0"));
    let body = redeem.body.unwrap();
    assert_eq!(
        body.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["token", "state", "code_verifier"]
    );
    assert_eq!(body["state"], query[4].1);
    // The initiating window hears about the session, not the focused one.
    assert_eq!(
        fixture.windows.events(),
        [("forge-2".to_string(), HostEvent::AuthReady)]
    );

    // A callback replay finds no verifier and redeems nothing.
    let before = fixture.server.requests().len();
    assert!(fixture.auth.handle_callback(&link).await);
    assert_eq!(fixture.server.requests().len(), before);

    let adopted = fixture.auth.adopt("forge-2").await.unwrap();
    assert_eq!(adopted.return_to, "/inbox");
    let (value, secure) = fixture.session_cookie().unwrap();
    assert!(secure);
    // The renderer replays the cookie the server signed, so the server accepts it.
    assert!(
        forge_identity::session_token_from_cookies(
            &format!("{SESSION_COOKIE}={value}"),
            true,
            SECRET
        )
        .is_ok()
    );
    assert_eq!(fixture.renderer.cookies()["theme"].0, "dark");
    // The return route belongs to the initiating window only, once.
    assert_eq!(fixture.auth.adopt("forge-1").await.unwrap().return_to, "/");
}

#[tokio::test]
async fn redeems_a_pasted_connection_code_and_reports_rejections() {
    let fixture = Fixture::new();
    fixture.auth.begin("forge-1", None).await.unwrap();
    let code = fixture.browser_signs_in();
    fixture.auth.complete(code.clone()).await.unwrap();
    assert_eq!(
        fixture.windows.events(),
        [("forge-1".to_string(), HostEvent::AuthReady)]
    );
    assert_eq!(fixture.auth.adopt("forge-1").await.unwrap().return_to, "/");
    assert!(fixture.session_cookie().is_some());

    let message = |result: Result<(), BridgeError>| result.unwrap_err().to_string();
    assert_eq!(
        message(fixture.auth.complete("%E0%A4%A".into()).await),
        "URI malformed"
    );
    assert_eq!(
        message(fixture.auth.complete("not-a-code".into()).await),
        "Code verifier not found."
    );
    assert_eq!(
        message(fixture.auth.complete(code).await),
        "Code verifier not found."
    );

    // A code whose verifier does not match: the server rejects it, the focused
    // window gets the server's message, and the manual entry does not throw.
    fixture.auth.begin("forge-1", None).await.unwrap();
    let opened = fixture.opened.lock().unwrap().last().cloned().unwrap();
    let state = Url::parse(&opened)
        .unwrap()
        .query_pairs()
        .find(|(key, _)| key == "state")
        .unwrap()
        .1
        .into_owned();
    let forged = fixture.server.issue(&state, "not-the-challenge");
    fixture.auth.complete(forged).await.unwrap();
    assert_eq!(
        fixture.windows.events(),
        [(
            "focused".to_string(),
            HostEvent::AuthError {
                message: "The desktop authorization could not be verified.".into()
            }
        )]
    );
}

#[tokio::test]
async fn restores_the_stored_session_after_a_restart_until_it_expires() {
    let first = Fixture::new();
    first.auth.begin("forge-1", None).await.unwrap();
    first.auth.complete(first.browser_signs_in()).await.unwrap();

    // Electron's jar format, holding the decoded cookie value.
    let jar = first.jar();
    let stored = &jar[SESSION_COOKIE];
    assert_eq!(stored["expires"], "2026-12-18T00:00:00.000Z");
    assert!(
        forge_identity::verify_session_token(stored["value"].as_str().unwrap(), SECRET).is_ok()
    );

    let restarted = Fixture::sharing(first.server.clone(), first.secrets.clone());
    assert!(restarted.session_cookie().is_none());
    assert!(restarted.auth.restore().unwrap());
    assert!(restarted.session_cookie().is_some());
    assert_eq!(
        restarted.auth.adopt("forge-1").await.unwrap().return_to,
        "/"
    );

    let later = Fixture::sharing(first.server.clone(), first.secrets.clone());
    *later.now.lock().unwrap() += Duration::days(8);
    assert!(!later.auth.restore().unwrap());
    assert!(later.session_cookie().is_none());
}

#[tokio::test]
async fn signs_out_locally_when_the_server_is_offline() {
    let fixture = Fixture::new();
    fixture.auth.begin("forge-1", None).await.unwrap();
    fixture
        .auth
        .complete(fixture.browser_signs_in())
        .await
        .unwrap();
    fixture.auth.adopt("forge-1").await.unwrap();
    fixture.windows.events();

    fixture.server.offline.store(true, Ordering::SeqCst);
    fixture.auth.sign_out().await.unwrap();
    assert_eq!(fixture.jar(), json!({}));
    assert!(fixture.session_cookie().is_none());
    assert_eq!(fixture.renderer.cookies()["theme"].0, "dark");
    assert!(!fixture.auth.restore().unwrap());
    // A transport failure is not a server error, so no window is told.
    assert!(fixture.windows.events().is_empty());

    fixture.server.offline.store(false, Ordering::SeqCst);
    assert_eq!(
        fixture.auth.adopt("forge-1").await.unwrap_err().to_string(),
        "The desktop authentication session is not valid."
    );
}

#[tokio::test]
async fn revokes_the_server_session_when_online() {
    let fixture = Fixture::new();
    fixture.auth.begin("forge-1", None).await.unwrap();
    fixture
        .auth
        .complete(fixture.browser_signs_in())
        .await
        .unwrap();
    assert_eq!(fixture.server.sessions.lock().unwrap().len(), 1);

    fixture.auth.sign_out().await.unwrap();
    let sign_out = fixture.server.requests().pop().unwrap();
    assert_eq!(sign_out.url, "https://forge.example/api/auth/sign-out");
    assert!(sign_out.headers["cookie"].starts_with(&format!("{SESSION_COOKIE}=")));
    assert!(fixture.server.sessions.lock().unwrap().is_empty());
    assert_eq!(fixture.jar(), json!({}));
}

#[tokio::test]
async fn forgets_the_request_when_the_browser_cannot_open() {
    let fixture = Fixture::new();
    fixture.auth.begin("forge-1", None).await.unwrap();
    fixture
        .auth
        .complete(fixture.browser_signs_in())
        .await
        .unwrap();
    fixture.auth.adopt("forge-1").await.unwrap();

    fixture.browser_available.store(false, Ordering::SeqCst);
    assert_eq!(
        fixture
            .auth
            .begin("forge-2", Some("/inbox".into()))
            .await
            .unwrap_err()
            .to_string(),
        "No browser."
    );
    // The session is still valid, but the failed request left no return route.
    assert_eq!(fixture.auth.adopt("forge-2").await.unwrap().return_to, "/");
}

#[tokio::test]
async fn falls_back_to_the_focused_window_when_the_initiator_closed() {
    let fixture = Fixture::new();
    fixture.auth.begin("forge-2", None).await.unwrap();
    fixture
        .windows
        .labels
        .lock()
        .unwrap()
        .retain(|label| label != "forge-2");
    fixture
        .auth
        .complete(fixture.browser_signs_in())
        .await
        .unwrap();
    assert_eq!(
        fixture.windows.events(),
        [("focused".to_string(), HostEvent::AuthReady)]
    );
}

/// `apps/forge/electron/shared/desktop-auth-contract.json`, which the Electron
/// client is held to in `desktop-auth-contract.test.ts`.
fn contract() -> Value {
    serde_json::from_str(include_str!(
        "../../../../../apps/forge/electron/shared/desktop-auth-contract.json"
    ))
    .unwrap()
}

fn header_lines(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line.as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn matches_the_electron_contract_for_the_code_exchange() {
    let contract = contract();
    let exchange = &contract["exchange"];
    let text = |value: &Value| value.as_str().unwrap().to_string();
    let now = DateTime::parse_from_rfc3339(contract["now"].as_str().unwrap())
        .unwrap()
        .with_timezone(&Utc);

    assert_eq!(
        protocol::callback_token(&text(&exchange["callback"]), protocol::DESKTOP_AUTH_SCHEME),
        Some(text(&exchange["code"]))
    );
    let decoded = protocol::decode_authorization_code(&text(&exchange["code"])).unwrap();
    assert_eq!(
        decoded.identifier,
        Some(exchange["request"]["body"]["token"].clone())
    );
    assert_eq!(decoded.state, Some(text(&exchange["state"])));

    // The host sends Electron's request body for the shared code and verifier.
    let fixture = Fixture::new();
    fixture
        .auth
        .state()
        .verifiers
        .insert(text(&exchange["state"]), text(&exchange["verifier"]));
    fixture
        .auth
        .complete(text(&exchange["code"]))
        .await
        .unwrap();
    let redeem = fixture.server.requests().pop().unwrap();
    assert_eq!(redeem.url, text(&exchange["request"]["url"]));
    assert_eq!(
        serde_json::to_string(&redeem.body.unwrap()).unwrap(),
        serde_json::to_string(&exchange["request"]["body"]).unwrap()
    );

    let stored =
        cookies::merge_set_cookie(&header_lines(&exchange["setCookie"]), None, now).unwrap();
    assert_eq!(stored, exchange["jar"].to_string());
    assert_eq!(
        cookies::cookie_header(&stored, now),
        text(&exchange["cookieHeader"])
    );
    let renderer: Vec<(String, String)> =
        serde_json::from_value(exchange["rendererCookies"].clone()).unwrap();
    assert_eq!(
        cookies::renderer_auth_cookies(&text(&exchange["cookieHeader"])),
        renderer
    );
}

#[test]
fn matches_the_electron_contract_for_cookie_jar_merges() {
    let contract = contract();
    let now = DateTime::parse_from_rfc3339(contract["now"].as_str().unwrap())
        .unwrap()
        .with_timezone(&Utc);
    for merge in contract["jarMerges"].as_array().unwrap() {
        let name = merge["name"].as_str().unwrap();
        let previous = (!merge["previous"].is_null()).then(|| merge["previous"].to_string());
        let stored =
            cookies::merge_set_cookie(&header_lines(&merge["setCookie"]), previous.as_deref(), now)
                .unwrap();
        assert_eq!(stored, merge["jar"].to_string(), "{name}");
        assert_eq!(
            cookies::cookie_header(&stored, now),
            merge["cookieHeader"].as_str().unwrap(),
            "{name}"
        );
    }
}
