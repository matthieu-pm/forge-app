use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Request, header},
    response::{Html, IntoResponse},
    routing::get,
};
use forge_server::desktop_document_policy::{
    DESKTOP_CONTENT_SECURITY_POLICY, desktop_document_policy, is_desktop_user_agent,
};
use tower::ServiceExt;

const DESKTOP: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Forge-Desktop/0.1.0";
const BROWSER: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";

async fn headers(router: Router, uri: &str, user_agent: &str) -> HeaderMap {
    router
        .oneshot(
            Request::builder()
                .uri(uri)
                .header(header::USER_AGENT, user_agent)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
        .headers()
        .clone()
}

fn documents() -> Router {
    Router::new()
        .route(
            "/",
            get(|| async { Html("<!doctype html><title>Forge</title>") }),
        )
        .route(
            "/preview",
            get(|| async {
                (
                    [(
                        header::CONTENT_SECURITY_POLICY,
                        "sandbox; default-src 'none'",
                    )],
                    Html("<p>preview</p>"),
                )
                    .into_response()
            }),
        )
        .layer(axum::middleware::from_fn(desktop_document_policy))
}

#[test]
fn matches_the_electron_packaged_policy() {
    let source = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../apps/forge/electron/main/security.ts"
    ))
    .unwrap();
    let electron: String = source
        .split("\"Content-Security-Policy\"] = [")
        .nth(1)
        .and_then(|rest| rest.split('"').nth(1))
        .unwrap()
        .to_string();
    assert_eq!(electron, DESKTOP_CONTENT_SECURITY_POLICY);
    assert!(is_desktop_user_agent(DESKTOP));
    assert!(!is_desktop_user_agent(BROWSER));
    assert!(!is_desktop_user_agent("Forge-Desktop/0.1.0"));
}

#[tokio::test]
async fn sends_the_policy_to_the_desktop_host_only() {
    let desktop = headers(documents(), "/", DESKTOP).await;
    assert_eq!(
        desktop[header::CONTENT_SECURITY_POLICY],
        DESKTOP_CONTENT_SECURITY_POLICY
    );
    assert_eq!(desktop[header::VARY], "user-agent");
    let browser = headers(documents(), "/", BROWSER).await;
    assert!(!browser.contains_key(header::CONTENT_SECURITY_POLICY));
    assert_eq!(browser[header::VARY], "user-agent");
}

#[tokio::test]
async fn keeps_a_policy_the_response_already_has() {
    let preview = headers(documents(), "/preview", DESKTOP).await;
    assert_eq!(
        preview
            .get_all(header::CONTENT_SECURITY_POLICY)
            .iter()
            .collect::<Vec<_>>(),
        ["sandbox; default-src 'none'"]
    );
}

#[tokio::test]
async fn covers_every_route_of_the_application_router() {
    let live = headers(forge_server::router(), "/api/health/live", DESKTOP).await;
    assert_eq!(
        live[header::CONTENT_SECURITY_POLICY],
        DESKTOP_CONTENT_SECURITY_POLICY
    );
    assert!(!live.contains_key(header::VARY));
    let browser = headers(forge_server::router(), "/api/health/live", BROWSER).await;
    assert!(!browser.contains_key(header::CONTENT_SECURITY_POLICY));
}
