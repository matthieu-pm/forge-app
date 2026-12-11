//! HTTP transport for the auth client, injectable so tests never reach a server.

use async_trait::async_trait;

pub struct AuthRequest {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

pub struct AuthResponse {
    pub status: u16,
    /// Every `Set-Cookie` header value, in order.
    pub set_cookie: Vec<String>,
    pub body: Vec<u8>,
}

#[async_trait]
pub trait AuthHttp: Send + Sync {
    /// `Err` carries a transport failure; HTTP error statuses are responses.
    async fn send(&self, request: AuthRequest) -> Result<AuthResponse, String>;
}

/// Like the Electron main-process `fetch`: follows redirects, sends no
/// ambient cookies (`credentials: "omit"`).
pub struct ReqwestAuthHttp(reqwest::Client);

impl ReqwestAuthHttp {
    pub fn new() -> Result<Self, String> {
        reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(30))
            .build()
            .map(Self)
            .map_err(|error| error.to_string())
    }
}

#[async_trait]
impl AuthHttp for ReqwestAuthHttp {
    async fn send(&self, request: AuthRequest) -> Result<AuthResponse, String> {
        let method = reqwest::Method::from_bytes(request.method.as_bytes())
            .map_err(|error| error.to_string())?;
        let mut builder = self.0.request(method, &request.url);
        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }
        if let Some(body) = request.body {
            builder = builder.body(body);
        }
        // Node's fetch reports every transport failure as "fetch failed".
        let response = builder
            .send()
            .await
            .map_err(|_| "fetch failed".to_string())?;
        let status = response.status().as_u16();
        let set_cookie = response
            .headers()
            .get_all(reqwest::header::SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok().map(str::to_string))
            .collect();
        let body = response
            .bytes()
            .await
            .map_err(|_| "fetch failed".to_string())?
            .to_vec();
        Ok(AuthResponse {
            status,
            set_cookie,
            body,
        })
    }
}
