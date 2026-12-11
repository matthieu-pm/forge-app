//! Reviewed staging/preview peers. A short-lived service identity is sent only
//! to the reviewed peer origin, and such requests never follow redirects.
use super::Fault;
use super::{Env, var};
use serde_json::Value;
use std::sync::LazyLock;
use url::Url;

static POLICY: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../data/deployment-policy.json"))
        .expect("reviewed resource policy")
});

pub struct Staging;
impl Staging {
    fn field(section: &str, key: &str) -> &'static str {
        POLICY[section][key].as_str().expect("policy field")
    }
    pub fn web_project_id() -> &'static str {
        Self::field("staging", "webProjectId")
    }
    pub fn runtime_project_id() -> &'static str {
        Self::field("staging", "runtimeProjectId")
    }
    pub fn web_origin() -> &'static str {
        Self::field("staging", "webOrigin")
    }
    pub fn runtime_origin() -> &'static str {
        Self::field("staging", "runtimeOrigin")
    }
    pub fn project_id(service: &str) -> &'static str {
        if service == "web" {
            Self::web_project_id()
        } else {
            Self::runtime_project_id()
        }
    }
    /// `(branchId, database)` for the staging or preview profile.
    pub fn database(preview: bool) -> (&'static str, &'static str) {
        let section = &POLICY[if preview { "preview" } else { "staging" }]["database"];
        (
            section["branchId"].as_str().expect("policy field"),
            section["database"].as_str().expect("policy field"),
        )
    }
}

pub fn is_preview(env: &Env) -> bool {
    var(env, "FORGE_RESOURCE_PROFILE") == Some("preview")
}

pub fn runtime_origin(env: &Env) -> Option<String> {
    if is_preview(env) {
        crate::deployment::preview_peer(env)
    } else {
        var(env, "EVE_AGENT_RUNTIME_URL").map(str::to_owned)
    }
}

pub fn app_origin(env: &Env) -> Option<String> {
    if is_preview(env) {
        crate::deployment::preview_peer(env)
    } else {
        var(env, "FORGE_APP_ORIGIN").map(str::to_owned)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Identity {
    /// Outside staging and preview: an ordinary request.
    None,
    /// Attach `x-vercel-trusted-oidc-idp-token` and refuse redirects.
    Required,
}

/// `fetchWithStagingIdentity`'s destination decision.
pub fn identity(env: &Env, url: &Url) -> Result<Identity, &'static str> {
    let preview = is_preview(env);
    if !preview && var(env, "FORGE_ENVIRONMENT") != Some("staging") {
        return Ok(Identity::None);
    }
    let peer = if preview {
        crate::deployment::preview_peer(env)
    } else {
        match var(env, "VERCEL_PROJECT_ID") {
            Some(id) if id == Staging::web_project_id() => Some(Staging::runtime_origin().into()),
            Some(id) if id == Staging::runtime_project_id() => Some(Staging::web_origin().into()),
            _ => None,
        }
    };
    if peer.as_deref() != Some(url.origin().ascii_serialization().as_str()) {
        return Err("Staging service identity cannot be sent to this origin.");
    }
    Ok(Identity::Required)
}

pub const OIDC_HEADER: &str = "x-vercel-trusted-oidc-idp-token";

/// The deployment's short-lived OIDC token; hosts receive it from Vercel.
pub fn oidc_token(env: &Env) -> Result<&str, &'static str> {
    var(env, "VERCEL_OIDC_TOKEN")
        .filter(|t| !t.is_empty())
        .ok_or("The Vercel OIDC token is unavailable.")
}

/// An outbound operator/peer request. Hosts never follow redirects for these.
#[derive(Debug, Clone)]
pub struct Outbound {
    pub method: &'static str,
    pub url: Url,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub timeout: std::time::Duration,
}

impl Outbound {
    pub fn new(method: &'static str, url: Url, timeout_ms: u64) -> Self {
        Self {
            method,
            url,
            headers: Vec::new(),
            body: None,
            timeout: std::time::Duration::from_millis(timeout_ms),
        }
    }
    pub fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        let name = name.to_ascii_lowercase();
        self.headers.retain(|(n, _)| *n != name);
        self.headers.push((name, value.into()));
        self
    }
    pub fn json(mut self, body: &Value) -> Self {
        self.body = Some(crate::canonical::javascript_stringify(body).into_bytes());
        self.header("content-type", "application/json")
    }
}

#[derive(Debug, Clone)]
pub struct Inbound {
    pub status: u16,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
}

impl Inbound {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
    pub fn json_content(&self) -> bool {
        self.content_type
            .as_deref()
            .is_some_and(|t| t.contains("application/json"))
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// Hosts provide an HTTP implementation; acceptance tests route in process.
/// Errors are opaque: transport messages may contain URLs or credentials.
#[async_trait::async_trait]
pub trait Transport: Send + Sync {
    async fn send(&self, request: Outbound) -> Result<Inbound, Fault>;
}

/// `stagingServiceFetch`: an ordinary request outside staging/preview; inside
/// them only the reviewed peer receives the deployment's service identity.
pub async fn send_with_identity(
    env: &Env,
    transport: &dyn Transport,
    request: Outbound,
) -> Result<Inbound, Fault> {
    let request = match identity(env, &request.url).map_err(|_| Fault)? {
        Identity::None => request,
        Identity::Required => {
            let token = oidc_token(env).map_err(|_| Fault)?.to_owned();
            request.header(OIDC_HEADER, token)
        }
    };
    transport.send(request).await
}
