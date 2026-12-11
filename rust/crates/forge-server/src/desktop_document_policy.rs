//! The packaged desktop CSP from `apps/forge/electron/main/security.ts`.
//!
//! Electron rewrote response headers from the application origin and added this
//! policy when a response had none. WKWebView cannot rewrite headers of remote
//! pages, so the origin sends the same policy to the desktop host itself,
//! recognized by the `Forge-Desktop/<version>` user agent both hosts send.
//! Browsers get no new policy.

use axum::{
    extract::Request,
    http::{HeaderValue, header},
    middleware::Next,
    response::Response,
};

pub const DESKTOP_CONTENT_SECURITY_POLICY: &str = "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https:; font-src 'self' data:; connect-src 'self' https: wss:; object-src 'none'; base-uri 'self'; frame-ancestors 'none'; form-action 'self'";

const DESKTOP_USER_AGENT_MARKER: &str = " Forge-Desktop/";

pub fn is_desktop_user_agent(user_agent: &str) -> bool {
    user_agent.contains(DESKTOP_USER_AGENT_MARKER)
}

pub async fn desktop_document_policy(request: Request, next: Next) -> Response {
    let desktop = request
        .headers()
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .is_some_and(is_desktop_user_agent);
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    let document = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.trim_start().starts_with("text/html"));
    // A shared cache must not hand one host's document to the other.
    if document {
        headers.append(header::VARY, HeaderValue::from_static("user-agent"));
    }
    if desktop && !headers.contains_key(header::CONTENT_SECURITY_POLICY) {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(DESKTOP_CONTENT_SECURITY_POLICY),
        );
    }
    response
}
