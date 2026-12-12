//! Runtime operations channels, mirroring `production-environment-check.test.ts`,
//! `health-acceptance.test.ts` and the runtime half of observability acceptance.
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use forge_agent_runtime::operations::{self, Settings};
use forge_core::operations::Fault;
use forge_core::operations::{
    Env,
    peer::{Inbound, Outbound, Transport},
    time,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

const TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const CHALLENGE: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const REVISION: &str = "0123456789abcdef0123456789abcdef01234567";

fn now() -> i64 {
    time::parse("2026-10-29T20:00:00Z").unwrap()
}

type Responder = Box<dyn Fn(&Outbound) -> Result<Inbound, Fault> + Send + Sync>;
struct Fake {
    sent: Mutex<Vec<Outbound>>,
    respond: Responder,
}
impl Fake {
    fn new(
        respond: impl Fn(&Outbound) -> Result<Inbound, Fault> + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            sent: Mutex::default(),
            respond: Box::new(respond),
        })
    }
    fn sent(&self) -> Vec<Outbound> {
        self.sent.lock().unwrap().clone()
    }
}
#[async_trait::async_trait]
impl Transport for Fake {
    async fn send(&self, request: Outbound) -> Result<Inbound, Fault> {
        self.sent.lock().unwrap().push(request.clone());
        (self.respond)(&request)
    }
}
fn inbound(status: u16, content_type: Option<&str>, body: &str) -> Inbound {
    Inbound {
        status,
        content_type: content_type.map(str::to_owned),
        body: body.as_bytes().to_vec(),
    }
}
fn digest(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

fn router(env: &Env, transport: Arc<Fake>) -> Router {
    operations::router(Settings {
        env: env.clone(),
        transport,
        clock: now,
        journal: None,
    })
}

async fn send(
    router: Router,
    request: Request<Body>,
) -> (StatusCode, axum::http::HeaderMap, String) {
    let response = router.oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, headers, String::from_utf8(body.to_vec()).unwrap())
}

fn production() -> Env {
    [
        ("FORGE_ENVIRONMENT", "production"),
        ("FORGE_APP_ORIGIN", "https://app.example.test"),
        (
            "FORGE_AGENT_CHANNEL_SECRET",
            &"private-channel-secret-".repeat(3),
        ),
        ("FORGE_ENVIRONMENT_CHECK_TOKEN_SHA256", &digest(TOKEN)),
        ("FORGE_ENVIRONMENT_CHECK_EXPIRES_AT", "2026-10-29T20:30:00Z"),
        ("VERCEL_DEPLOYMENT_ID", "dpl_test"),
        ("FORGE_SOURCE_REVISION", "source-revision"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect()
}

fn environment_request(secret: &str, expected: &str) -> Request<Body> {
    Request::get("/internal/environment")
        .header("authorization", format!("Bearer {secret}"))
        .header("x-environment-check-challenge", CHALLENGE)
        .header("x-forge-expected-app-origin", expected)
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn liveness_needs_no_dependencies_and_readiness_checks_configuration() {
    let fake = Fake::new(|_| Err(Fault));
    let env: Env = [
        ("FORGE_ENVIRONMENT", "development"),
        ("FORGE_APP_ORIGIN", "http://localhost:3000"),
        (
            "FORGE_AGENT_CHANNEL_SECRET",
            "valid-test-secret-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    for (path, environment, status, body) in [
        (
            "/health/live",
            Env::new(),
            200,
            json!({"status":"ok","code":"ALIVE"}),
        ),
        (
            "/health/ready",
            env.clone(),
            200,
            json!({"status":"ok","code":"READY"}),
        ),
        (
            "/health/ready",
            Env::new(),
            503,
            json!({"status":"unhealthy","code":"CONFIGURATION_INVALID"}),
        ),
    ] {
        let (code, headers, text) = send(
            router(&environment, fake.clone()),
            Request::get(path).body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(code.as_u16(), status, "{path}");
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), body);
        assert_eq!(headers["cache-control"], "no-store");
        assert_eq!(headers["x-content-type-options"], "nosniff");
    }
    for (environment, status, body) in [
        (
            env.clone(),
            200,
            json!({"ok":true,"status":"ready","workflowId":"forge-native-runtime"}),
        ),
        (Env::new(), 503, json!({"ok":false,"status":"unavailable"})),
    ] {
        for method in ["GET", "HEAD"] {
            let (code, headers, text) = send(
                router(&environment, fake.clone()),
                Request::builder()
                    .method(method)
                    .uri("/eve/v1/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(code.as_u16(), status, "{method} /eve/v1/health");
            assert_eq!(headers["cache-control"], "no-store");
            if method == "GET" {
                assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), body);
            }
        }
    }
    // A staging-scoped runtime without its reviewed isolation is not ready.
    let mut staging = env;
    staging.insert("FORGE_ENVIRONMENT".into(), "staging".into());
    let (code, _, _) = send(
        router(&staging, fake.clone()),
        Request::get("/health/ready").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(code, StatusCode::SERVICE_UNAVAILABLE);
    assert!(fake.sent().is_empty());
}

#[tokio::test]
async fn production_environment_check_denies_absent_expired_or_wrong_authority_before_any_callback()
{
    let mut expired = production();
    expired.insert(
        "FORGE_ENVIRONMENT_CHECK_EXPIRES_AT".into(),
        time::iso(now()),
    );
    let mut wrong = production();
    wrong.insert(
        "FORGE_ENVIRONMENT_CHECK_TOKEN_SHA256".into(),
        "c".repeat(64),
    );
    for env in [Env::new(), expired, wrong] {
        let fake = Fake::new(|_| unreachable!("denied probe reached a callback"));
        let (status, headers, body) = send(
            router(&env, fake.clone()),
            environment_request(TOKEN, "https://app.example.test"),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, "");
        assert_eq!(headers["cache-control"], "no-store");
        assert!(fake.sent().is_empty());
    }
}

#[tokio::test]
async fn production_environment_check_calls_only_the_anonymous_session_endpoint() {
    let fake = Fake::new(|_| Ok(inbound(200, Some("application/json"), "null")));
    let (status, _, text) = send(
        router(&production(), fake.clone()),
        environment_request(TOKEN, "https://app.example.test"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let body: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(body["challenge"], CHALLENGE);
    assert_eq!(
        body["deployment"],
        json!({"id":"dpl_test","sourceRevision":"source-revision"})
    );
    assert_eq!(body["configuration"]["ready"], true);
    assert_eq!(body["configuration"]["environment"], "production");
    assert_eq!(body["configuration"]["service"], "runtime");
    assert_eq!(
        body["callback"],
        json!({"originMatchesExpected": true, "reachable": true, "status": 200})
    );
    let sent = fake.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].url.as_str(),
        "https://app.example.test/api/auth/get-session"
    );
    assert_eq!(sent[0].method, "GET");
    assert!(
        sent[0]
            .headers
            .iter()
            .all(|(name, _)| name != "authorization" && name != "cookie")
    );
    assert_eq!(
        sent[0].headers,
        vec![("cache-control".to_owned(), "no-store".to_owned())]
    );
    for secret in ["https://app.example.test", "private-channel-secret-", TOKEN] {
        assert!(!text.contains(secret));
    }
}

#[tokio::test]
async fn production_environment_check_reports_mismatch_and_rejects_unverified_callbacks() {
    let mut unexpected = production();
    unexpected.insert(
        "FORGE_APP_ORIGIN".into(),
        "https://unexpected.example.test".into(),
    );
    let fake = Fake::new(|_| unreachable!("mismatched origin was contacted"));
    let (_, _, text) = send(
        router(&unexpected, fake.clone()),
        environment_request(TOKEN, "https://app.example.test"),
    )
    .await;
    let body: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        body["callback"],
        json!({"originMatchesExpected": false, "reachable": false, "status": null})
    );
    assert!(!text.contains("unexpected.example.test"));
    assert!(fake.sent().is_empty());

    for (status, content_type, payload) in [
        (302, None, ""),
        (200, Some("text/html"), "login page"),
        (
            200,
            Some("application/json"),
            r#"{"user":"must-not-be-returned"}"#,
        ),
    ] {
        let fake = Fake::new(move |_| Ok(inbound(status, content_type, payload)));
        let (_, _, text) = send(
            router(&production(), fake),
            environment_request(TOKEN, "https://app.example.test"),
        )
        .await;
        let body: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(body["callback"]["originMatchesExpected"], true);
        assert_eq!(body["callback"]["reachable"], false);
        assert_eq!(body["callback"]["status"], status);
        assert!(!text.contains("must-not-be-returned"));
    }
}

#[tokio::test]
async fn production_environment_check_redacts_invalid_configuration_and_network_errors() {
    for (key, value) in [
        ("FORGE_APP_ORIGIN", "invalid-private-origin"),
        ("EVE_EVAL_FIXTURE_MODE", "true"),
        ("FORGE_ENVIRONMENT", "development"),
    ] {
        let mut env = production();
        env.insert(key.into(), value.into());
        let fake = Fake::new(|_| unreachable!("invalid configuration reached a callback"));
        let (status, headers, text) = send(
            router(&env, fake.clone()),
            environment_request(TOKEN, "https://app.example.test"),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{key}");
        assert_eq!(text, r#"{"error":"Environment check failed"}"#);
        assert_eq!(headers["cache-control"], "no-store");
        assert!(fake.sent().is_empty());
    }
    for expected in [
        "http://app.example.test",
        "https://app.example.test/",
        "https://user@app.example.test",
    ] {
        let fake = Fake::new(|_| unreachable!("invalid expected origin reached a callback"));
        let (status, _, _) = send(
            router(&production(), fake),
            environment_request(TOKEN, expected),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{expected}");
    }
    let (status, _, text) = send(
        router(&production(), Fake::new(|_| Err(Fault))),
        environment_request(TOKEN, "https://app.example.test"),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(text, r#"{"error":"Environment check failed"}"#);
}

static POLICY: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| {
    serde_json::from_str(include_str!("../../forge-core/data/deployment-policy.json")).unwrap()
});
fn staging_field(key: &str) -> String {
    POLICY["staging"][key].as_str().unwrap().to_owned()
}

/// A reviewed staging runtime. Values are configuration text only; every
/// outbound request in these tests goes to an in-memory transport.
fn staging_runtime() -> Env {
    [
        ("FORGE_ENVIRONMENT", "staging".to_owned()),
        ("VERCEL", "1".to_owned()),
        ("VERCEL_PROJECT_ID", staging_field("runtimeProjectId")),
        ("FORGE_EXTERNAL_INTEGRATIONS", "disabled".to_owned()),
        ("FORGE_AGENT_CHANNEL_SECRET", "s".repeat(32)),
        ("FORGE_APP_ORIGIN", staging_field("webOrigin")),
        ("VERCEL_OIDC_TOKEN", "oidc-fixture".to_owned()),
        ("VERCEL_DEPLOYMENT_ID", "dpl_runtime".to_owned()),
        ("FORGE_SOURCE_REVISION", REVISION.to_owned()),
        ("FORGE_ENVIRONMENT_CHECK_TOKEN_SHA256", digest(TOKEN)),
        (
            "FORGE_ENVIRONMENT_CHECK_EXPIRES_AT",
            "2026-10-29T20:30:00Z".to_owned(),
        ),
        ("FORGE_OPERATIONS_CHECK_TOKEN_SHA256", digest(TOKEN)),
        (
            "FORGE_OPERATIONS_CHECK_EXPIRES_AT",
            "2026-10-29T21:00:00Z".to_owned(),
        ),
        ("FORGE_OBSERVABILITY_CHECK_TOKEN_SHA256", digest(TOKEN)),
        (
            "FORGE_OBSERVABILITY_CHECK_EXPIRES_AT",
            "2026-10-29T21:00:00Z".to_owned(),
        ),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect()
}

#[tokio::test]
async fn staging_environment_check_requires_the_reviewed_callback_identity() {
    let database = POLICY["staging"]["database"].clone();
    let callback = json!({"database": {
        "challenge": CHALLENGE,
        "branch": database["branchId"],
        "database": database["database"],
    }});
    let reply = callback.to_string();
    let fake = Fake::new(move |_| Ok(inbound(200, Some("application/json"), &reply)));
    let (status, _, text) = send(
        router(&staging_runtime(), fake.clone()),
        environment_request(TOKEN, ""),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap(),
        json!({"deployment": {"id": "dpl_runtime", "sourceRevision": REVISION}, "callback": callback})
    );
    let sent = fake.sent();
    assert_eq!(
        sent[0].url.as_str(),
        format!("{}/api/internal/environment", staging_field("webOrigin"))
    );
    let header = |name: &str| {
        sent[0]
            .headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
    };
    assert_eq!(header("authorization"), Some(format!("Bearer {TOKEN}")));
    assert_eq!(
        header("x-environment-check-challenge").as_deref(),
        Some(CHALLENGE)
    );
    assert_eq!(
        header("x-vercel-trusted-oidc-idp-token").as_deref(),
        Some("oidc-fixture")
    );

    for wrong in [
        json!({"database": {"challenge": "c".repeat(32), "branch": database["branchId"], "database": database["database"]}}),
        json!({"database": {"challenge": CHALLENGE, "branch": "br-production", "database": database["database"]}}),
        json!({}),
    ] {
        let reply = wrong.to_string();
        let fake = Fake::new(move |_| Ok(inbound(200, Some("application/json"), &reply)));
        let (status, _, text) = send(
            router(&staging_runtime(), fake),
            environment_request(TOKEN, ""),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(text, r#"{"error":"Environment check failed"}"#);
    }
}

fn alert(revision: &str) -> Value {
    json!({
        "version": 1,
        "objectiveVersion": 1,
        "id": "f".repeat(64),
        "environment": "staging",
        "code": "SWEEP_STALE",
        "signal": "agent.retention",
        "severity": "page",
        "runbookUrl": format!("https://github.com/matthieu-pm/forge-app/blob/{revision}/docs/operations/readiness-and-alerts.md"),
    })
}
fn post(path: &str, token: &str, body: String) -> Request<Body> {
    Request::post(path)
        .header("authorization", format!("Bearer {token}"))
        .header("x-environment-check-challenge", CHALLENGE)
        .body(Body::from(body))
        .unwrap()
}

#[tokio::test]
async fn operator_inbox_denies_before_collection_and_accepts_only_a_source_pinned_page() {
    let fake = Fake::new(|_| unreachable!("the inbox never calls out"));
    let mut cases: Vec<(Env, StatusCode)> = vec![(staging_runtime(), StatusCode::OK)];
    for (key, value) in [
        ("FORGE_ENVIRONMENT", "production"),
        ("VERCEL_PROJECT_ID", "prj_other"),
        (
            "FORGE_OPERATIONS_CHECK_EXPIRES_AT",
            "2026-10-29T22:00:00.001Z",
        ),
        ("FORGE_OPERATIONS_CHECK_EXPIRES_AT", "not-a-date"),
    ] {
        let mut env = staging_runtime();
        env.insert(key.into(), value.into());
        cases.push((env, StatusCode::NOT_FOUND));
    }
    for (env, expected) in cases {
        let (status, headers, text) = send(
            router(&env, fake.clone()),
            post(
                "/internal/operations-inbox",
                TOKEN,
                alert(REVISION).to_string(),
            ),
        )
        .await;
        assert_eq!(status, expected);
        assert_eq!(headers["cache-control"], "no-store");
        if expected == StatusCode::OK {
            assert_eq!(
                serde_json::from_str::<Value>(&text).unwrap(),
                json!({"challenge": CHALLENGE, "accepted": true, "id": "f".repeat(64)})
            );
        } else {
            assert_eq!(text, "");
        }
    }
    let (status, _, _) = send(
        router(&staging_runtime(), fake.clone()),
        post(
            "/internal/operations-inbox",
            &"z".repeat(43),
            alert(REVISION).to_string(),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let mut extra = alert(REVISION);
    extra["payload"] = json!("x".repeat(2_048));
    for body in [
        alert(&"e".repeat(40)).to_string(),
        json!({"code": "SWEEP_STALE"}).to_string(),
        extra.to_string(),
        "{".into(),
    ] {
        let (status, _, text) = send(
            router(&staging_runtime(), fake.clone()),
            post("/internal/operations-inbox", TOKEN, body),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(text, r#"{"error":"Environment check failed"}"#);
    }
    let response = router(&staging_runtime(), fake.clone())
        .oneshot(
            Request::get("/internal/operations-inbox")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
}

#[tokio::test]
async fn runtime_observability_fails_one_synthetic_worker_inside_the_callers_correlation() {
    let fake = Fake::new(|_| unreachable!("the worker never calls out"));
    let envelope = json!({
        "correlationId": "11111111-1111-4111-8111-111111111111",
        "requestId": "22222222-2222-4222-8222-222222222222",
        "commandId": "33333333-3333-4333-8333-333333333333",
        "runId": "44444444-4444-4444-8444-444444444444",
    });
    let request = Request::post("/internal/observability-check")
        .header("authorization", format!("Bearer {TOKEN}"))
        .header("x-environment-check-challenge", CHALLENGE)
        .header(
            "x-correlation-id",
            envelope["correlationId"].as_str().unwrap(),
        )
        .body(Body::from(envelope.to_string()))
        .unwrap();
    let response = router(&staging_runtime(), fake.clone())
        .oneshot(request)
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()["x-correlation-id"],
        envelope["correlationId"].as_str().unwrap()
    );
    assert!(response.headers().contains_key("x-request-id"));
    let body: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(
        body,
        json!({
            "challenge": CHALLENGE,
            "deploymentId": "dpl_runtime",
            "sourceRevision": REVISION,
            "outcome": "failed",
            "errorCode": "WORKER_EXECUTION_FAILED",
            "envelope": envelope,
        })
    );
    let mut extra = envelope.clone();
    extra["tenant"] = json!("x");
    for body in [extra.to_string(), "x".repeat(1_025)] {
        let (status, _, text) = send(
            router(&staging_runtime(), fake.clone()),
            post("/internal/observability-check", TOKEN, body),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(text, r#"{"error":"Environment check failed"}"#);
    }
    let mut web = staging_runtime();
    web.insert("VERCEL_PROJECT_ID".into(), staging_field("webProjectId"));
    let (status, headers, text) = send(
        router(&web, fake.clone()),
        post("/internal/observability-check", TOKEN, envelope.to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(text, "");
    assert!(!headers.contains_key("x-request-id"));
}
