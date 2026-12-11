//! The ChatGPT plan connection, ported from `model-broker/chatgpt-connection.ts`
//! and `apps/forge/shared/chatgpt-oauth.ts`.
//!
//! Sign-in runs a loopback OAuth/OIDC authorization-code flow with PKCE against
//! the OpenAI issuer. Tokens never reach the renderer: the profile is kept in
//! the Keychain, and the access token is handed to the Codex app-server only
//! through its environment.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared};
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use rand::{RngCore, rngs::OsRng};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;

use crate::secrets::SecretStore;

pub const CHATGPT_ISSUER: &str = "https://auth.openai.com";
pub const CHATGPT_RESOURCE: &str = "https://api.openai.com/v1";
pub const CHATGPT_PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
pub const CHATGPT_SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
/// Keychain item holding the profile (Electron's `chatgpt/account.enc`).
const ACCOUNT_KEY: &str = "chatgpt.account";
const LOGIN_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const LOGIN_FAILED: &str =
    "ChatGPT sign-in could not be completed. Try again and allow ChatGPT plan usage.";

#[derive(Clone, Debug, PartialEq)]
pub struct PlanProfile {
    pub email: Option<String>,
    pub plan_enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RuntimeModel {
    pub id: String,
    pub display_name: String,
    pub supported_reasoning_efforts: Vec<String>,
    pub context_window_tokens: Option<serde_json::Number>,
}

/// What the Codex app-server adapter needs from the plan connection.
#[async_trait]
pub trait ChatGptPlan: Send + Sync {
    async fn profile(&self) -> Result<Option<PlanProfile>, String>;
    async fn models(&self) -> Result<Vec<RuntimeModel>, String>;
    async fn access_token(&self) -> Result<String, String>;
    async fn login(&self) -> Result<Value, String>;
    fn cancel_login(&self);
}

/// Network access for discovery, token exchange, keys and the model catalog.
#[async_trait]
pub trait ChatGptHttp: Send + Sync {
    async fn get(
        &self,
        url: &str,
        bearer: Option<&str>,
        timeout: Duration,
    ) -> Result<(u16, Value), String>;
    async fn post_form(&self, url: &str, form: &[(String, String)])
    -> Result<(u16, Value), String>;
}

/// No redirects are followed (`redirect: "error"`).
pub struct ReqwestChatGptHttp(reqwest::Client);

impl ReqwestChatGptHttp {
    pub fn new() -> Result<Self, String> {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map(Self)
            .map_err(|error| error.to_string())
    }
}

async fn json_response(response: reqwest::Response) -> Result<(u16, Value), String> {
    let status = response.status();
    if status.is_redirection() {
        return Err("Unexpected redirect.".into());
    }
    let body = response.bytes().await.map_err(|error| error.to_string())?;
    Ok((
        status.as_u16(),
        serde_json::from_slice(&body).unwrap_or(Value::Null),
    ))
}

#[async_trait]
impl ChatGptHttp for ReqwestChatGptHttp {
    async fn get(
        &self,
        url: &str,
        bearer: Option<&str>,
        timeout: Duration,
    ) -> Result<(u16, Value), String> {
        let mut request = self.0.get(url).timeout(timeout);
        if let Some(token) = bearer {
            request = request.bearer_auth(token);
        }
        json_response(request.send().await.map_err(|error| error.to_string())?).await
    }

    async fn post_form(
        &self,
        url: &str,
        form: &[(String, String)],
    ) -> Result<(u16, Value), String> {
        let response = self
            .0
            .post(url)
            .header(header::ACCEPT, "application/json")
            .form(form)
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|error| error.to_string())?;
        json_response(response).await
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Discovery {
    issuer: String,
    authorization_endpoint: Url,
    token_endpoint: Url,
    jwks_uri: Url,
    #[serde(default)]
    revocation_endpoint: Option<Url>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Tokens {
    pub id_token: Option<String>,
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub expires_in: Option<f64>,
    pub scope: Option<String>,
}

impl Tokens {
    /// `chatGPTTokensSchema`: strings are non-empty and `expires_in` positive.
    fn parse(value: Value) -> Result<Self, String> {
        let tokens: Tokens =
            serde_json::from_value(value).map_err(|_| "ChatGPT returned an invalid response.")?;
        let empty = [
            &tokens.id_token,
            &tokens.access_token,
            &tokens.refresh_token,
        ]
        .into_iter()
        .any(|token| token.as_deref() == Some(""));
        if empty || tokens.expires_in.is_some_and(|expires| expires <= 0.0) {
            return Err("ChatGPT returned an invalid response.".into());
        }
        Ok(tokens)
    }
}

fn scopes(scope: &str) -> Vec<String> {
    scope.split_whitespace().map(str::to_string).collect()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    client_id: String,
    subject: String,
    email: Option<String>,
    access_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refresh_token: Option<String>,
    id_token: String,
    expires_at: i64,
    scopes: Vec<String>,
}

/// `callbackClientId`: the registration the authorization server returned.
pub fn callback_client_id(
    params: &[(String, String)],
    expected_state: &str,
    existing_client_id: Option<&str>,
) -> Result<String, String> {
    let get = |name: &str| {
        params
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    if get("state") != Some(expected_state) {
        return Err("ChatGPT sign-in could not be verified.".into());
    }
    if get("error").is_some() {
        return Err("ChatGPT sign-in was cancelled or declined.".into());
    }
    let client_id = get("client_id").or(existing_client_id);
    let incomplete = !client_id.is_some_and(|id| id.starts_with("oaiapp_"))
        || existing_client_id.is_some_and(|existing| client_id != Some(existing))
        || get("code").is_none_or(str::is_empty);
    if incomplete {
        return Err("ChatGPT registration is incomplete. Please try again.".into());
    }
    Ok(client_id.unwrap_or_default().to_string())
}

/// `parseChatGPTModels`: the account's listed models, in catalog order.
pub fn parse_chatgpt_models(value: &Value) -> Result<Vec<RuntimeModel>, String> {
    let invalid = || "ChatGPT returned an invalid model catalog.".to_string();
    let models = value
        .get("models")
        .and_then(Value::as_array)
        .ok_or_else(invalid)?;
    let mut parsed = Vec::new();
    for model in models {
        let text = |key: &str| {
            model
                .get(key)
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
        };
        let (Some(slug), Some(name), Some(visibility)) = (
            text("slug"),
            text("display_name"),
            model.get("visibility").and_then(Value::as_str),
        ) else {
            return Err(invalid());
        };
        let efforts = match model.get("supported_reasoning_levels") {
            None => Vec::new(),
            Some(Value::Array(levels)) => levels
                .iter()
                .map(|level| {
                    level
                        .get("effort")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .ok_or_else(invalid)
                })
                .collect::<Result<_, _>>()?,
            Some(_) => return Err(invalid()),
        };
        let context = match model.get("context_window") {
            None => None,
            Some(Value::Number(number)) if number.as_f64().is_some_and(|n| n > 0.0) => {
                Some(number.clone())
            }
            Some(_) => return Err(invalid()),
        };
        if visibility == "list" {
            parsed.push(RuntimeModel {
                id: slug.into(),
                display_name: name.into(),
                supported_reasoning_efforts: efforts,
                context_window_tokens: context,
            });
        }
    }
    Ok(parsed)
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    nonce: String,
    #[allow(dead_code)]
    iat: i64,
    #[serde(default)]
    email: Value,
}

struct Identity {
    subject: String,
    email: Option<String>,
}

/// `verifyChatGPTIdentity` against one key set: signature, issuer, audience,
/// required `sub`/`exp`/`iat`/`nonce` and 5 seconds of clock tolerance.
fn verify_identity(token: &str, client_id: &str, nonce: &str, keys: &JwkSet) -> Option<Identity> {
    let header = decode_header(token).ok()?;
    if !matches!(
        header.alg,
        Algorithm::RS256
            | Algorithm::RS384
            | Algorithm::RS512
            | Algorithm::PS256
            | Algorithm::PS384
            | Algorithm::PS512
            | Algorithm::ES256
            | Algorithm::ES384
            | Algorithm::EdDSA
    ) {
        return None;
    }
    let mut validation = Validation::new(header.alg);
    validation.leeway = 5;
    validation.validate_nbf = true;
    validation.set_issuer(&[CHATGPT_ISSUER]);
    validation.set_audience(&[client_id]);
    validation.set_required_spec_claims(&["sub", "exp", "iat", "nonce"]);
    keys.keys
        .iter()
        .filter(|key| {
            header
                .kid
                .as_ref()
                .is_none_or(|kid| key.common.key_id.as_ref() == Some(kid))
        })
        .filter_map(|key| DecodingKey::from_jwk(key).ok())
        .find_map(|key| decode::<Claims>(token, &key, &validation).ok())
        .map(|decoded| decoded.claims)
        .filter(|claims| !claims.sub.is_empty() && claims.nonce == nonce)
        .map(|claims| Identity {
            subject: claims.sub,
            email: claims.email.as_str().map(str::to_string),
        })
}

fn random_url_token(bytes: usize) -> String {
    let mut buffer = vec![0u8; bytes];
    OsRng.fill_bytes(&mut buffer);
    URL_SAFE_NO_PAD.encode(buffer)
}

pub type BrowserOpener = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;
pub type Millis = Arc<dyn Fn() -> i64 + Send + Sync>;
type LoginFuture = Shared<BoxFuture<'static, Result<Value, String>>>;

struct Inner {
    directory: PathBuf,
    secrets: Arc<dyn SecretStore>,
    http: Arc<dyn ChatGptHttp>,
    open_browser: BrowserOpener,
    now: Millis,
    discovery: tokio::sync::Mutex<Option<Discovery>>,
    keys: tokio::sync::Mutex<Option<JwkSet>>,
    refresh: tokio::sync::Mutex<()>,
    login: Mutex<Option<LoginFuture>>,
    cancel: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
}

#[derive(Clone)]
pub struct ChatGptConnection(Arc<Inner>);

impl ChatGptConnection {
    pub fn new(
        user_data: &Path,
        secrets: Arc<dyn SecretStore>,
        http: Arc<dyn ChatGptHttp>,
        open_browser: BrowserOpener,
        now: Millis,
    ) -> Self {
        Self(Arc::new(Inner {
            directory: user_data.join("chatgpt"),
            secrets,
            http,
            open_browser,
            now,
            discovery: tokio::sync::Mutex::new(None),
            keys: tokio::sync::Mutex::new(None),
            refresh: tokio::sync::Mutex::new(()),
            login: Mutex::new(None),
            cancel: Mutex::new(None),
        }))
    }
}

impl Inner {
    fn write(&self, name: &str, content: &str) -> Result<(), String> {
        use std::io::Write;
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.directory)
            .map_err(|error| error.to_string())?;
        let target = self.directory.join(name);
        let temporary = self
            .directory
            .join(format!("{name}.{}.tmp", uuid::Uuid::new_v4()));
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)
            .map_err(|error| error.to_string())?;
        file.write_all(content.as_bytes())
            .map_err(|error| error.to_string())?;
        std::fs::rename(&temporary, &target).map_err(|error| error.to_string())
    }

    fn read_file(&self, name: &str) -> Result<Option<String>, String> {
        match std::fs::read_to_string(self.directory.join(name)) {
            Ok(content) => Ok(Some(content)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn read(&self) -> Result<Option<Profile>, String> {
        let unreadable = || "ChatGPT credentials could not be read from secure local storage.";
        let Some(stored) = self.secrets.get(ACCOUNT_KEY).map_err(|_| unreadable())? else {
            return Ok(None);
        };
        let profile: Profile = serde_json::from_str(&stored).map_err(|_| unreadable())?;
        if !profile.client_id.starts_with("oaiapp_") {
            return Err(unreadable().into());
        }
        Ok(Some(profile))
    }

    fn save(&self, profile: &Profile) -> Result<(), String> {
        let encoded = serde_json::to_string(profile).map_err(|error| error.to_string())?;
        self.secrets
            .set(ACCOUNT_KEY, &encoded)
            .map_err(|_| "Secure ChatGPT storage is unavailable on this device.".into())
    }

    fn registration(&self) -> Result<Option<String>, String> {
        match self.read_file("client-id")? {
            None => Ok(None),
            Some(id) if id.starts_with("oaiapp_") => Ok(Some(id)),
            Some(_) => Err("The stored ChatGPT registration is invalid.".into()),
        }
    }

    fn host_id(&self) -> Result<String, String> {
        if let Some(id) = self.read_file("host-id")? {
            let valid = id.len() == 45
                && id.starts_with("urn:uuid:")
                && id[9..]
                    .chars()
                    .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c) || c == '-');
            if !valid {
                return Err("The stored ChatGPT host identifier is invalid.".into());
            }
            return Ok(id);
        }
        let id = format!("urn:uuid:{}", uuid::Uuid::new_v4());
        self.write("host-id", &id)?;
        Ok(id)
    }

    async fn discovery(&self) -> Result<Discovery, String> {
        let mut cached = self.discovery.lock().await;
        if let Some(discovery) = cached.as_ref() {
            return Ok(discovery.clone());
        }
        let unavailable = || "ChatGPT sign-in is unavailable. Try again.".to_string();
        let (status, body) = self
            .http
            .get(
                &format!("{CHATGPT_ISSUER}/.well-known/openid-configuration"),
                None,
                Duration::from_secs(15),
            )
            .await
            .map_err(|_| unavailable())?;
        if !(200..300).contains(&status) {
            return Err(unavailable());
        }
        let discovery: Discovery = serde_json::from_value(body).map_err(|_| unavailable())?;
        if discovery.issuer != CHATGPT_ISSUER {
            return Err(unavailable());
        }
        for endpoint in [
            &discovery.authorization_endpoint,
            &discovery.token_endpoint,
            &discovery.jwks_uri,
        ]
        .into_iter()
        .chain(discovery.revocation_endpoint.iter())
        {
            if endpoint.origin().ascii_serialization() != CHATGPT_ISSUER {
                return Err("Invalid ChatGPT discovery endpoint.".into());
            }
        }
        *cached = Some(discovery.clone());
        Ok(discovery)
    }

    async fn exchange(&self, form: Vec<(String, String)>) -> Result<Tokens, String> {
        let discovery = self.discovery().await?;
        let (status, body) = self
            .http
            .post_form(discovery.token_endpoint.as_str(), &form)
            .await
            .map_err(|_| "ChatGPT sign-in is unavailable. Try again.".to_string())?;
        if !(200..300).contains(&status) {
            return Err(if status == 400 || status == 401 {
                "ChatGPT authorization expired. Continue with ChatGPT again.".into()
            } else {
                "ChatGPT sign-in is unavailable. Try again.".into()
            });
        }
        Tokens::parse(body)
    }

    async fn verify(&self, token: &str, client_id: &str, nonce: &str) -> Result<Identity, String> {
        let unverified = || "ChatGPT identity could not be verified.".to_string();
        let discovery = self.discovery().await?;
        let mut keys = self.keys.lock().await;
        if let Some(identity) = keys
            .as_ref()
            .and_then(|keys| verify_identity(token, client_id, nonce, keys))
        {
            return Ok(identity);
        }
        // Keys rotate; fetch the current set once when the cached one cannot verify.
        let (status, body) = self
            .http
            .get(discovery.jwks_uri.as_str(), None, Duration::from_secs(15))
            .await
            .map_err(|_| unverified())?;
        if !(200..300).contains(&status) {
            return Err(unverified());
        }
        let fetched: JwkSet = serde_json::from_value(body).map_err(|_| unverified())?;
        let identity = verify_identity(token, client_id, nonce, &fetched).ok_or_else(unverified)?;
        *keys = Some(fetched);
        Ok(identity)
    }

    async fn renew(&self, profile: Profile) -> Result<Profile, String> {
        let Some(refresh_token) = profile.refresh_token.clone() else {
            return Err("Continue with ChatGPT again to reconnect your plan.".into());
        };
        let tokens = self
            .exchange(vec![
                ("grant_type".into(), "refresh_token".into()),
                ("client_id".into(), profile.client_id.clone()),
                ("refresh_token".into(), refresh_token),
                ("resource".into(), CHATGPT_RESOURCE.into()),
            ])
            .await?;
        let (Some(access_token), Some(expires_in)) = (tokens.access_token, tokens.expires_in)
        else {
            return Err("ChatGPT returned an incomplete session.".into());
        };
        let next = Profile {
            access_token,
            refresh_token: tokens.refresh_token.or(profile.refresh_token.clone()),
            expires_at: (self.now)() + (expires_in * 1000.0) as i64,
            scopes: tokens
                .scope
                .as_deref()
                .map(scopes)
                .unwrap_or(profile.scopes.clone()),
            ..profile
        };
        self.save(&next)?;
        if !next.scopes.iter().any(|scope| scope == CHATGPT_PLAN_SCOPE) {
            return Err("ChatGPT plan usage is no longer enabled. Reconnect your account.".into());
        }
        Ok(next)
    }

    async fn access_token(&self) -> Result<String, String> {
        let not_enabled =
            || "Continue with ChatGPT and allow plan usage to use models.".to_string();
        let profile = self.read()?.ok_or_else(not_enabled)?;
        if !profile
            .scopes
            .iter()
            .any(|scope| scope == CHATGPT_PLAN_SCOPE)
        {
            return Err(not_enabled());
        }
        if profile.expires_at > (self.now)() + 60_000 {
            return Ok(profile.access_token);
        }
        // Concurrent callers share one refresh, then read its result.
        let _refresh = self.refresh.lock().await;
        let current = self.read()?.ok_or_else(not_enabled)?;
        if current.expires_at > (self.now)() + 60_000 {
            return Ok(current.access_token);
        }
        Ok(self.renew(current).await?.access_token)
    }

    async fn authorize(self: Arc<Self>) -> Result<Value, String> {
        let existing = self.read()?;
        let registered = match &existing {
            Some(profile) => Some(profile.client_id.clone()),
            None => self.registration()?,
        };
        let host_id = self.host_id()?;
        let discovery = self.discovery().await?;
        let state = random_url_token(32);
        let nonce = random_url_token(32);
        let verifier = random_url_token(64);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|_| "The ChatGPT callback could not start.".to_string())?;
        let port = listener
            .local_addr()
            .map_err(|_| "The ChatGPT callback could not start.".to_string())?
            .port();
        let redirect_uri = format!("http://127.0.0.1:{port}/auth/callback");
        let (done_sender, done) = tokio::sync::oneshot::channel::<Result<(), String>>();
        let callback = Arc::new(Callback {
            connection: Arc::clone(&self),
            state: state.clone(),
            nonce: nonce.clone(),
            verifier: verifier.clone(),
            redirect_uri: redirect_uri.clone(),
            registered: registered.clone(),
            existing: existing.clone(),
            consumed: Mutex::new(false),
            done: Mutex::new(Some(done_sender)),
        });
        let (stop_server, server_stopped) = tokio::sync::oneshot::channel::<()>();
        let router = axum::Router::new()
            .fallback(handle_callback)
            .with_state(Arc::clone(&callback));
        tokio::spawn(async move {
            let _ = axum::serve(listener, router)
                .with_graceful_shutdown(async {
                    let _ = server_stopped.await;
                })
                .await;
        });
        let (cancel_sender, cancelled) = tokio::sync::oneshot::channel();
        *self.cancel.lock().expect("cancel lock") = Some(cancel_sender);

        let mut url = discovery.authorization_endpoint.clone();
        url.set_query(None);
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair(
                    "client_id",
                    registered.as_deref().unwrap_or("dynamic_agent_client"),
                )
                .append_pair("ext_agent_host_id", &host_id);
            match (&registered, &existing) {
                (Some(_), existing) => {
                    if let Some(profile) = existing {
                        query.append_pair("id_token_hint", &profile.id_token);
                        if let Some(email) = &profile.email {
                            query.append_pair("login_hint", email);
                        }
                    }
                }
                (None, _) => {
                    query.append_pair("agent_name_hint", "Forge");
                }
            }
            query
                .append_pair("response_type", "code")
                .append_pair("redirect_uri", &redirect_uri)
                .append_pair("scope", CHATGPT_SCOPES)
                .append_pair("resource", CHATGPT_RESOURCE)
                .append_pair("state", &state)
                .append_pair("nonce", &nonce)
                .append_pair("code_challenge_method", "S256")
                .append_pair("code_challenge", &forge_identity::pkce_challenge(&verifier));
        }
        let result = if (self.open_browser)(url.as_str()).is_err() {
            Err("Open the system browser to continue with ChatGPT.".to_string())
        } else {
            tokio::select! {
                result = done => result.unwrap_or_else(|_| Err(LOGIN_FAILED.into())),
                _ = cancelled => Err("ChatGPT sign-in was cancelled.".into()),
                _ = tokio::time::sleep(LOGIN_TIMEOUT) => Err("ChatGPT sign-in timed out. Please try again.".into()),
            }
        };
        // Any callback still running sees the attempt as finished.
        callback.done.lock().expect("done lock").take();
        let _ = stop_server.send(());
        self.cancel.lock().expect("cancel lock").take();
        result.map(|()| json!({ "type": "chatgpt", "connected": true }))
    }
}

struct Callback {
    connection: Arc<Inner>,
    state: String,
    nonce: String,
    verifier: String,
    redirect_uri: String,
    registered: Option<String>,
    existing: Option<Profile>,
    consumed: Mutex<bool>,
    done: Mutex<Option<tokio::sync::oneshot::Sender<Result<(), String>>>>,
}

impl Callback {
    fn finished(&self) -> bool {
        self.done.lock().expect("done lock").is_none()
    }

    fn finish(&self, result: Result<(), String>) {
        if let Some(done) = self.done.lock().expect("done lock").take() {
            let _ = done.send(result);
        }
    }

    async fn complete(&self, params: &[(String, String)]) -> Result<(), String> {
        let connection = &self.connection;
        let client_id = callback_client_id(params, &self.state, self.registered.as_deref())?;
        // Retain the issued registration even if the single-use code expires.
        connection.write("client-id", &client_id)?;
        let code = params
            .iter()
            .find(|(key, _)| key == "code")
            .map(|(_, value)| value.clone())
            .unwrap_or_default();
        let tokens = connection
            .exchange(vec![
                ("grant_type".into(), "authorization_code".into()),
                ("client_id".into(), client_id.clone()),
                ("code".into(), code),
                ("code_verifier".into(), self.verifier.clone()),
                ("redirect_uri".into(), self.redirect_uri.clone()),
                ("resource".into(), CHATGPT_RESOURCE.into()),
            ])
            .await?;
        let (Some(id_token), Some(access_token), Some(expires_in)) =
            (tokens.id_token, tokens.access_token, tokens.expires_in)
        else {
            return Err("ChatGPT returned an incomplete session.".into());
        };
        let identity = connection
            .verify(&id_token, &client_id, &self.nonce)
            .await?;
        if self
            .existing
            .as_ref()
            .is_some_and(|existing| existing.subject != identity.subject)
        {
            return Err(
                "ChatGPT returned a different account. Sign in with the connected account.".into(),
            );
        }
        let profile = Profile {
            client_id,
            subject: identity.subject,
            email: identity.email,
            id_token,
            access_token,
            refresh_token: tokens.refresh_token,
            scopes: tokens.scope.as_deref().map(scopes).unwrap_or_default(),
            expires_at: (connection.now)() + (expires_in * 1000.0) as i64,
        };
        if self.finished() {
            return Err("ChatGPT sign-in expired.".into());
        }
        connection.save(&profile)?;
        if !profile
            .scopes
            .iter()
            .any(|scope| scope == CHATGPT_PLAN_SCOPE)
        {
            return Err(
                "ChatGPT plan usage was not enabled. Continue with ChatGPT again and allow plan usage."
                    .into(),
            );
        }
        Ok(())
    }
}

async fn handle_callback(State(callback): State<Arc<Callback>>, request: Request) -> Response {
    let respond = |status: StatusCode, body: &'static str| {
        let mut response = (status, body).into_response();
        let headers = response.headers_mut();
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; charset=utf-8"),
        );
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'none'"),
        );
        response
    };
    if request.method() != Method::GET || request.uri().path() != "/auth/callback" {
        return respond(StatusCode::NOT_FOUND, "");
    }
    let params: Vec<(String, String)> =
        url::form_urlencoded::parse(request.uri().query().unwrap_or_default().as_bytes())
            .into_owned()
            .collect();
    {
        let mut consumed = callback.consumed.lock().expect("consumed lock");
        let state = params
            .iter()
            .find(|(key, _)| key == "state")
            .map(|(_, value)| value.as_str());
        if *consumed || state != Some(callback.state.as_str()) {
            return respond(
                StatusCode::BAD_REQUEST,
                "Invalid or expired sign-in attempt.",
            );
        }
        *consumed = true;
    }
    match callback.complete(&params).await {
        Ok(()) => {
            callback.finish(Ok(()));
            respond(
                StatusCode::OK,
                "ChatGPT is connected to Forge. You can return to the app.",
            )
        }
        Err(_) => {
            callback.finish(Err(LOGIN_FAILED.into()));
            respond(
                StatusCode::BAD_REQUEST,
                "ChatGPT could not be connected. Return to Forge and try again.",
            )
        }
    }
}

#[async_trait]
impl ChatGptPlan for ChatGptConnection {
    async fn profile(&self) -> Result<Option<PlanProfile>, String> {
        Ok(self.0.read()?.map(|profile| PlanProfile {
            email: profile.email,
            plan_enabled: profile
                .scopes
                .iter()
                .any(|scope| scope == CHATGPT_PLAN_SCOPE),
        }))
    }

    async fn models(&self) -> Result<Vec<RuntimeModel>, String> {
        let token = self.0.access_token().await?;
        let unavailable = || {
            "ChatGPT models could not be loaded. Reconnect your account or try again.".to_string()
        };
        let (status, body) = self
            .0
            .http
            .get(
                &format!("{CHATGPT_RESOURCE}/models"),
                Some(&token),
                Duration::from_secs(20),
            )
            .await
            .map_err(|_| unavailable())?;
        if !(200..300).contains(&status) {
            return Err(unavailable());
        }
        parse_chatgpt_models(&body)
    }

    async fn access_token(&self) -> Result<String, String> {
        self.0.access_token().await
    }

    async fn login(&self) -> Result<Value, String> {
        let login = {
            let mut slot = self.0.login.lock().expect("login lock");
            match slot.as_ref() {
                Some(login) => login.clone(),
                None => {
                    let inner = Arc::clone(&self.0);
                    let login = async move {
                        let result = Arc::clone(&inner).authorize().await;
                        inner.login.lock().expect("login lock").take();
                        result
                    }
                    .boxed()
                    .shared();
                    *slot = Some(login.clone());
                    login
                }
            }
        };
        login.await
    }

    fn cancel_login(&self) {
        if let Some(cancel) = self.0.cancel.lock().expect("cancel lock").take() {
            let _ = cancel.send(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::MemorySecrets;

    fn params(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn accepts_only_a_complete_registration_callback() {
        let ok = params(&[("state", "s"), ("client_id", "oaiapp_1"), ("code", "c")]);
        assert_eq!(callback_client_id(&ok, "s", None).unwrap(), "oaiapp_1");
        assert_eq!(
            callback_client_id(
                &params(&[("state", "s"), ("code", "c")]),
                "s",
                Some("oaiapp_1")
            )
            .unwrap(),
            "oaiapp_1"
        );
        let cases = [
            (
                ok.clone(),
                "other",
                None,
                "ChatGPT sign-in could not be verified.",
            ),
            (
                params(&[("state", "s"), ("error", "access_denied")]),
                "s",
                None,
                "ChatGPT sign-in was cancelled or declined.",
            ),
            (
                params(&[("state", "s"), ("code", "c")]),
                "s",
                None,
                "ChatGPT registration is incomplete. Please try again.",
            ),
            (
                params(&[("state", "s"), ("client_id", "app_1"), ("code", "c")]),
                "s",
                None,
                "ChatGPT registration is incomplete. Please try again.",
            ),
            (
                ok.clone(),
                "s",
                Some("oaiapp_2"),
                "ChatGPT registration is incomplete. Please try again.",
            ),
            (
                params(&[("state", "s"), ("client_id", "oaiapp_1"), ("code", "")]),
                "s",
                None,
                "ChatGPT registration is incomplete. Please try again.",
            ),
        ];
        for (params, state, existing, message) in cases {
            assert_eq!(
                callback_client_id(&params, state, existing).unwrap_err(),
                message
            );
        }
    }

    #[test]
    fn lists_only_listed_catalog_models() {
        let models = parse_chatgpt_models(&json!({ "models": [
            {
                "slug": "gpt-plan",
                "display_name": "GPT Plan",
                "visibility": "list",
                "supported_reasoning_levels": [{ "effort": "low" }, { "effort": "high" }],
                "context_window": 272000,
            },
            { "slug": "internal", "display_name": "Internal", "visibility": "hide" },
        ]}))
        .unwrap();
        assert_eq!(
            models,
            [RuntimeModel {
                id: "gpt-plan".into(),
                display_name: "GPT Plan".into(),
                supported_reasoning_efforts: vec!["low".into(), "high".into()],
                context_window_tokens: Some(272000.into()),
            }]
        );
        for invalid in [
            json!({}),
            json!({ "models": [{ "slug": "", "display_name": "A", "visibility": "list" }] }),
            json!({ "models": [{ "slug": "a", "display_name": "A", "visibility": "list", "context_window": 0 }] }),
            json!({ "models": [{ "slug": "a", "display_name": "A", "visibility": "list", "supported_reasoning_levels": [{}] }] }),
        ] {
            assert!(parse_chatgpt_models(&invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn rejects_empty_tokens_and_non_positive_lifetimes() {
        assert!(Tokens::parse(json!({ "access_token": "a", "expires_in": 60 })).is_ok());
        assert!(Tokens::parse(json!({ "access_token": "", "expires_in": 60 })).is_err());
        assert!(Tokens::parse(json!({ "access_token": "a", "expires_in": 0 })).is_err());
        assert!(Tokens::parse(json!({ "access_token": 1 })).is_err());
    }

    /// Discovery on the issuer origin and a scripted token endpoint.
    #[derive(Default)]
    struct FakeHttp {
        token_response: Mutex<Option<(u16, Value)>>,
        forms: Mutex<Vec<Vec<(String, String)>>>,
    }

    #[async_trait]
    impl ChatGptHttp for FakeHttp {
        async fn get(
            &self,
            url: &str,
            _: Option<&str>,
            _: Duration,
        ) -> Result<(u16, Value), String> {
            assert_eq!(
                url,
                "https://auth.openai.com/.well-known/openid-configuration"
            );
            Ok((
                200,
                json!({
                    "issuer": CHATGPT_ISSUER,
                    "authorization_endpoint": "https://auth.openai.com/oauth/authorize",
                    "token_endpoint": "https://auth.openai.com/oauth/token",
                    "jwks_uri": "https://auth.openai.com/.well-known/jwks.json",
                }),
            ))
        }
        async fn post_form(
            &self,
            url: &str,
            form: &[(String, String)],
        ) -> Result<(u16, Value), String> {
            assert_eq!(url, "https://auth.openai.com/oauth/token");
            self.forms.lock().unwrap().push(form.to_vec());
            Ok(self.token_response.lock().unwrap().clone().unwrap())
        }
    }

    const NOW: i64 = 1_796_947_200_000;

    fn connection(profile: Value) -> (ChatGptConnection, Arc<FakeHttp>, Arc<MemorySecrets>) {
        let secrets = Arc::new(MemorySecrets::default());
        secrets.set(ACCOUNT_KEY, &profile.to_string()).unwrap();
        let http = Arc::new(FakeHttp::default());
        let directory =
            std::env::temp_dir().join(format!("forge-chatgpt-{}", uuid::Uuid::new_v4()));
        let connection = ChatGptConnection::new(
            &directory,
            secrets.clone(),
            http.clone(),
            Arc::new(|_: &str| Ok(())),
            Arc::new(|| NOW),
        );
        (connection, http, secrets)
    }

    fn profile(expires_at: i64, scopes: &[&str]) -> Value {
        json!({
            "clientId": "oaiapp_1",
            "subject": "user-1",
            "email": "plan@example.test",
            "accessToken": "old",
            "refreshToken": "refresh-1",
            "idToken": "id-token",
            "expiresAt": expires_at,
            "scopes": scopes,
        })
    }

    #[tokio::test]
    async fn refreshes_the_plan_token_only_near_expiry() {
        let (connection, http, secrets) =
            connection(profile(NOW + 120_000, &["openid", CHATGPT_PLAN_SCOPE]));
        assert_eq!(connection.access_token().await.unwrap(), "old");
        assert!(http.forms.lock().unwrap().is_empty());
        assert_eq!(
            connection.profile().await.unwrap(),
            Some(PlanProfile {
                email: Some("plan@example.test".into()),
                plan_enabled: true
            })
        );

        secrets
            .set(
                ACCOUNT_KEY,
                &profile(NOW + 30_000, &["openid", CHATGPT_PLAN_SCOPE]).to_string(),
            )
            .unwrap();
        *http.token_response.lock().unwrap() = Some((
            200,
            json!({ "access_token": "new", "expires_in": 3600, "scope": format!("openid {CHATGPT_PLAN_SCOPE}") }),
        ));
        assert_eq!(connection.access_token().await.unwrap(), "new");
        assert_eq!(
            http.forms.lock().unwrap()[0],
            [
                ("grant_type".to_string(), "refresh_token".to_string()),
                ("client_id".into(), "oaiapp_1".into()),
                ("refresh_token".into(), "refresh-1".into()),
                ("resource".into(), CHATGPT_RESOURCE.into()),
            ]
        );
        let stored: Value =
            serde_json::from_str(&secrets.get(ACCOUNT_KEY).unwrap().unwrap()).unwrap();
        assert_eq!(stored["accessToken"], "new");
        assert_eq!(stored["refreshToken"], "refresh-1");
        assert_eq!(stored["expiresAt"], NOW + 3_600_000);
    }

    #[tokio::test]
    async fn asks_to_reconnect_when_the_refresh_is_refused_or_the_plan_is_off() {
        let (connection, http, _) = connection(profile(NOW, &["openid", CHATGPT_PLAN_SCOPE]));
        *http.token_response.lock().unwrap() = Some((401, json!({ "error": "invalid_grant" })));
        assert_eq!(
            connection.access_token().await.unwrap_err(),
            "ChatGPT authorization expired. Continue with ChatGPT again."
        );

        let (connection, _, _) = connection_without_plan();
        assert_eq!(
            connection.access_token().await.unwrap_err(),
            "Continue with ChatGPT and allow plan usage to use models."
        );
        assert!(!connection.profile().await.unwrap().unwrap().plan_enabled);
    }

    fn connection_without_plan() -> (ChatGptConnection, Arc<FakeHttp>, Arc<MemorySecrets>) {
        connection(profile(NOW + 120_000, &["openid"]))
    }
}
