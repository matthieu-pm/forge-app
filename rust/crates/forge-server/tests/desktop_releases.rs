use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Request, StatusCode, header},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use forge_server::{
    desktop_releases::Settings,
    router_with_state,
    state::{AppState, AuthSettings},
};
use forge_store::{Database, desktop_releases as store, schema_readiness};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::collections::HashMap;
use tower::ServiceExt;

const SECRET: &str = "release-secret";
const ORIGIN: &str = "https://downloads.example.test";

fn settings(pairs: &[(&str, &str)]) -> Settings {
    Settings::configured(
        &pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<HashMap<_, _>>(),
    )
}

async fn call(
    router: &Router,
    method: &str,
    uri: &str,
    authorization: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Value) {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(authorization) = authorization {
        request = request.header(header::AUTHORIZATION, authorization);
    }
    let body = body.map_or_else(Body::empty, |b| Body::from(b.to_string()));
    let response = router
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, headers, value)
}

const BEARER: Option<&str> = Some("Bearer release-secret");

fn signature(file: &str) -> String {
    STANDARD.encode(format!(
        "untrusted comment: signature from tauri secret key\nRUQfixture01234567890A==\ntrusted comment: timestamp:1796947200\tfile:{file}\nZml4dHVyZQ==\n"
    ))
}

fn artifact(version: &str, architecture: &str, kind: &str) -> Value {
    let extension = if kind == "tar.gz" { "app.tar.gz" } else { kind };
    let file = format!("Forge-{version}-{architecture}.{extension}");
    let mut artifact = json!({
        "platform": "darwin",
        "architecture": architecture,
        "kind": kind,
        "objectKey": format!("desktop/v{version}/darwin/{architecture}/{file}"),
        "sha256": format!("{:064x}", version.len() * 7 + architecture.len() * 3 + kind.len()),
        "sizeBytes": 4096,
    });
    if kind == "tar.gz" {
        artifact["signature"] = signature(&file).into();
    }
    artifact
}

fn release(version: &str, identities: &[&str]) -> Value {
    json!({
        "version": version,
        "releaseNotes": format!("Forge {version}"),
        "artifacts": identities.iter().map(|identity| {
            let (architecture, kind) = identity.split_once(':').unwrap();
            artifact(version, architecture, kind)
        }).collect::<Vec<_>>(),
    })
}

const ELECTRON: [&str; 4] = ["arm64:dmg", "arm64:zip", "x64:dmg", "x64:zip"];
const TAURI: [&str; 6] = [
    "arm64:dmg",
    "arm64:zip",
    "arm64:tar.gz",
    "x64:dmg",
    "x64:zip",
    "x64:tar.gz",
];

#[tokio::test]
async fn desktop_release_boundary_accepts_only_the_protected_bearer() {
    let router = router_with_state(AppState::default().with_desktop_releases(settings(&[(
        "FORGE_DESKTOP_RELEASE_API_SECRET",
        " release-secret ",
    )])));
    // The right credential reaches validation; nothing else does.
    let (status, _, body) = call(
        &router,
        "POST",
        "/api/internal/desktop/releases",
        BEARER,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        body,
        json!({"error": "The desktop release request is invalid."})
    );
    for authorization in [
        None,
        Some("Bearer another-secret"),
        Some("bearer release-secret"),
        Some("release-secret"),
        Some("Bearer "),
    ] {
        for uri in [
            "/api/internal/desktop/releases",
            "/api/internal/desktop/releases/v1/promote",
            "/api/internal/desktop/releases/v1/pause",
        ] {
            let (status, _, body) = call(&router, "POST", uri, authorization, None).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri} {authorization:?}");
            assert_eq!(body, json!({"error": "Unauthorized."}));
        }
    }
    let (status, _, _) = call(
        &router,
        "POST",
        "/api/internal/desktop/releases/1.2.3/promote",
        Some("Bearer  release-secret  "),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "trimmed credential passes");

    for unconfigured in [
        router_with_state(AppState::default()),
        router_with_state(
            AppState::default()
                .with_desktop_releases(settings(&[("FORGE_DESKTOP_RELEASE_API_SECRET", "  ")])),
        ),
    ] {
        let (status, _, _) = call(
            &unconfigured,
            "POST",
            "/api/internal/desktop/releases",
            Some("Bearer "),
            Some(json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
}

#[tokio::test]
async fn rejects_malformed_or_mutable_artifact_metadata_and_versions() {
    let router = router_with_state(
        AppState::default()
            .with_desktop_releases(settings(&[("FORGE_DESKTOP_RELEASE_API_SECRET", SECRET)])),
    );
    let (status, _, body) = call(
        &router,
        "POST",
        "/api/internal/desktop/releases",
        BEARER,
        Some(json!({
            "version": "1.2.3",
            "releaseNotes": "",
            "artifacts": [{
                "platform": "darwin",
                "architecture": "arm64",
                "kind": "dmg",
                "objectKey": "desktop/latest/Forge.dmg",
                "sha256": "not-a-checksum",
                "sizeBytes": 0,
            }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "The desktop release request is invalid.");
    let request = Request::builder()
        .method("POST")
        .uri("/api/internal/desktop/releases")
        .header(header::AUTHORIZATION, BEARER.unwrap())
        .body(Body::from("{not json"))
        .unwrap();
    assert_eq!(
        router.clone().oneshot(request).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    for action in ["promote", "pause"] {
        for version in ["v1.2.3", "1.2", "latest"] {
            let (status, _, body) = call(
                &router,
                "POST",
                &format!("/api/internal/desktop/releases/{version}/{action}"),
                BEARER,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert_eq!(body["error"], "Use a semantic version without a v prefix.");
        }
    }
}

#[tokio::test]
async fn update_feeds_reject_unsupported_architectures_before_reading() {
    let router = router_with_state(AppState::default());
    for uri in [
        "/api/desktop/updates/darwin/universal",
        "/api/desktop/updates/darwin/aarch64",
        "/api/desktop/updates/tauri/darwin/arm64/1.0.0",
        "/api/desktop/updates/tauri/darwin/i686/1.0.0",
    ] {
        let (status, headers, body) = call(&router, "GET", uri, None, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(body, json!({"error": "Unsupported architecture."}));
        assert!(headers.get(header::CACHE_CONTROL).is_none());
    }
    let (status, _, body) = call(
        &router,
        "GET",
        "/api/desktop/updates/tauri/darwin/aarch64/v1.0.0",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "Use a semantic version without a v prefix.");
    let (status, _, _) = call(&router, "GET", "/api/desktop/updates/linux/x64", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

async fn pool() -> PgPool {
    let url = std::env::var("FORGE_RUST_DESKTOP_RELEASES_TEST_DATABASE_URL")
        .expect("Use the disposable PostgreSQL milestone runner");
    let parsed = url::Url::parse(&url).unwrap();
    assert_eq!(parsed.host_str(), Some("127.0.0.1"));
    assert_eq!(parsed.path(), "/forge_rust_desktop_releases");
    let pool = PgPoolOptions::new()
        .max_connections(8)
        .connect(&url)
        .await
        .unwrap();
    sqlx::raw_sql("DELETE FROM desktop_releases; DROP SCHEMA IF EXISTS drizzle CASCADE")
        .execute(&pool)
        .await
        .unwrap();
    pool
}

fn app(pool: &PgPool, env: &[(&str, &str)]) -> Router {
    let auth = AuthSettings::new("x".repeat(32), "https://forge.example.test").unwrap();
    router_with_state(
        AppState::configured_database(Database::new(pool.clone()), auth, None)
            .with_desktop_releases(settings(env)),
    )
}

async fn states(pool: &PgPool) -> Vec<(String, String)> {
    sqlx::query_as("SELECT version,state FROM desktop_releases ORDER BY version")
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn post(router: &Router, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let (status, _, body) = call(router, "POST", uri, BEARER, body).await;
    (status, body)
}

async fn register(router: &Router, body: Value) -> (StatusCode, Value) {
    post(router, "/api/internal/desktop/releases", Some(body)).await
}

async fn act(router: &Router, version: &str, action: &str) -> (StatusCode, Value) {
    post(
        router,
        &format!("/api/internal/desktop/releases/{version}/{action}"),
        None,
    )
    .await
}

async fn get(router: &Router, uri: &str) -> (StatusCode, HeaderMap, Value) {
    call(router, "GET", uri, None, None).await
}

fn is_iso(value: &Value) -> bool {
    let text = value.as_str().unwrap();
    text.len() == 24 && text.ends_with('Z') && chrono::DateTime::parse_from_rfc3339(text).is_ok()
}

#[tokio::test]
async fn release_lifecycle_feeds_rollback_and_production_preflight() {
    let pool = pool().await;
    let base = [
        ("FORGE_DESKTOP_RELEASE_API_SECRET", SECRET),
        ("FORGE_DESKTOP_DOWNLOAD_ORIGIN", ORIGIN),
    ];
    let router = app(&pool, &base);

    // Nothing promoted: both feeds answer 204 with no body.
    for uri in [
        "/api/desktop/updates/darwin/arm64",
        "/api/desktop/updates/tauri/darwin/aarch64/1.0.0",
    ] {
        let (status, _, body) = get(&router, uri).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{uri}");
        assert_eq!(body, Value::Null);
    }

    // A missing download origin fails before anything is published.
    let unconfigured = app(&pool, &[("FORGE_DESKTOP_RELEASE_API_SECRET", SECRET)]);
    assert_eq!(
        register(&unconfigured, release("1.0.0", &ELECTRON)).await,
        (
            StatusCode::BAD_REQUEST,
            json!({"error": "FORGE_DESKTOP_DOWNLOAD_ORIGIN is not configured."})
        )
    );
    assert!(states(&pool).await.is_empty());

    let mut mismatched = release("1.0.0", &["arm64:dmg"]);
    mismatched["artifacts"][0]["objectKey"] = "desktop/v1.0.1/darwin/arm64/Forge.dmg".into();
    assert_eq!(
        register(&router, mismatched).await,
        (
            StatusCode::BAD_REQUEST,
            json!({"error": "Every artifact key must match the registered version."})
        )
    );

    // Partial registration, then completion, are idempotent and immutable.
    let (status, created) = register(&router, release("1.0.0", &ELECTRON[..3])).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(created["version"], "1.0.0");
    assert_eq!(created["state"], "draft");
    assert_eq!(
        created.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["id", "version", "state"]
    );
    assert_eq!(
        act(&router, "1.0.0", "promote").await,
        (
            StatusCode::BAD_REQUEST,
            json!({"error": "Desktop release is missing x64:zip."})
        )
    );
    let (status, again) = register(&router, release("1.0.0", &ELECTRON)).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(again["id"], created["id"]);
    let mut changed = release("1.0.0", &["arm64:zip"]);
    changed["artifacts"][0]["sha256"] = "f".repeat(64).into();
    assert_eq!(
        register(&router, changed).await,
        (
            StatusCode::BAD_REQUEST,
            json!({"error": "An immutable desktop artifact was registered with different metadata."})
        )
    );
    let url: String = sqlx::query_scalar(
        "SELECT public_url FROM desktop_release_artifacts WHERE object_key='desktop/v1.0.0/darwin/arm64/Forge-1.0.0-arm64.zip'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        url,
        "https://downloads.example.test/desktop/v1.0.0/darwin/arm64/Forge-1.0.0-arm64.zip"
    );

    assert_eq!(
        act(&router, "9.9.9", "promote").await,
        (
            StatusCode::BAD_REQUEST,
            json!({"error": "Desktop release not found."})
        )
    );
    let (status, promoted) = act(&router, "1.0.0", "promote").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        promoted,
        json!({"id": created["id"], "version": "1.0.0", "state": "promoted"})
    );
    assert_eq!(
        act(&router, "1.0.0", "promote").await,
        (
            StatusCode::BAD_REQUEST,
            json!({"error": "Only a draft, paused, or superseded release can be promoted."})
        )
    );
    assert_eq!(
        register(&router, release("1.0.0", &ELECTRON)).await,
        (
            StatusCode::BAD_REQUEST,
            json!({"error": "Only draft releases accept artifact registration."})
        )
    );

    // Electron's Squirrel feed keeps the source contract.
    let (status, headers, update) = get(&router, "/api/desktop/updates/darwin/arm64").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        update.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["url", "name", "notes", "pub_date"]
    );
    assert_eq!(
        update["url"],
        "https://downloads.example.test/desktop/v1.0.0/darwin/arm64/Forge-1.0.0-arm64.zip"
    );
    assert_eq!(update["name"], "1.0.0");
    assert_eq!(update["notes"], "Forge 1.0.0");
    assert!(is_iso(&update["pub_date"]));
    // An Electron-era release has no updater bundle for Tauri clients.
    let (status, _, _) = get(&router, "/api/desktop/updates/tauri/darwin/aarch64/0.9.0").await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // The bridge release: Electron gets the zip, Tauri gets the signed bundle.
    assert_eq!(
        register(&router, release("2.0.0", &TAURI)).await.0,
        StatusCode::CREATED
    );
    assert_eq!(act(&router, "2.0.0", "promote").await.0, StatusCode::OK);
    assert_eq!(
        states(&pool).await,
        [
            ("1.0.0".to_string(), "superseded".to_string()),
            ("2.0.0".to_string(), "promoted".to_string())
        ]
    );
    let (_, _, update) = get(&router, "/api/desktop/updates/darwin/x64").await;
    assert_eq!(
        update["url"],
        "https://downloads.example.test/desktop/v2.0.0/darwin/x64/Forge-2.0.0-x64.zip"
    );
    let (status, headers, tauri) =
        get(&router, "/api/desktop/updates/tauri/darwin/aarch64/1.9.0").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        tauri.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["version", "notes", "pub_date", "url", "signature"]
    );
    assert_eq!(tauri["version"], "2.0.0");
    assert_eq!(tauri["notes"], "Forge 2.0.0");
    assert_eq!(tauri["pub_date"], update["pub_date"]);
    assert_eq!(
        tauri["url"],
        "https://downloads.example.test/desktop/v2.0.0/darwin/arm64/Forge-2.0.0-arm64.app.tar.gz"
    );
    assert_eq!(
        tauri["signature"],
        signature("Forge-2.0.0-arm64.app.tar.gz")
    );
    let (status, _, _) = get(&router, "/api/desktop/updates/tauri/darwin/x86_64/2.0.0").await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "current clients are not re-offered"
    );

    // The public read lists every artifact in order and never the signature.
    let public = store::promoted(&pool).await.unwrap().unwrap().to_json();
    assert_eq!(
        public["artifacts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| format!(
                "{}:{}",
                a["architecture"].as_str().unwrap(),
                a["kind"].as_str().unwrap()
            ))
            .collect::<Vec<_>>(),
        [
            "arm64:dmg",
            "arm64:tar.gz",
            "arm64:zip",
            "x64:dmg",
            "x64:tar.gz",
            "x64:zip"
        ]
    );
    assert!(!public.to_string().contains("signature"));
    assert!(is_iso(&public["promotedAt"]));

    // A release carrying one updater bundle needs both.
    assert_eq!(
        register(
            &router,
            release("2.1.0", &[ELECTRON.as_slice(), &["x64:tar.gz"]].concat())
        )
        .await
        .0,
        StatusCode::CREATED
    );
    assert_eq!(
        act(&router, "2.1.0", "promote").await,
        (
            StatusCode::BAD_REQUEST,
            json!({"error": "Desktop release is missing arm64:tar.gz."})
        )
    );

    // The schema keeps signatures on updater bundles only.
    let release_id: uuid::Uuid =
        sqlx::query_scalar("SELECT id FROM desktop_releases WHERE version='2.1.0'")
            .fetch_one(&pool)
            .await
            .unwrap();
    for (kind, signature) in [("tar.gz", None), ("dmg", Some("c2ln"))] {
        let inserted = sqlx::query("INSERT INTO desktop_release_artifacts(release_id,platform,architecture,kind,object_key,public_url,sha256,size_bytes,updater_signature) VALUES($1,'darwin','arm64',$2,$3,'https://x.test/a',$4,1,$5)")
            .bind(release_id)
            .bind(kind)
            .bind(format!("desktop/v2.1.0/darwin/arm64/constraint.{kind}"))
            .bind("e".repeat(64))
            .bind(signature)
            .execute(&pool)
            .await;
        assert!(inserted.is_err(), "{kind}");
    }

    // Pause stops both feeds; promoting a fallback rolls clients back.
    assert_eq!(
        act(&router, "1.0.0", "pause").await,
        (
            StatusCode::BAD_REQUEST,
            json!({"error": "The promoted desktop release was not found."})
        )
    );
    assert_eq!(
        register(&router, release("2.0.1", &TAURI)).await.0,
        StatusCode::CREATED
    );
    assert_eq!(act(&router, "2.0.1", "promote").await.0, StatusCode::OK);
    let (status, paused) = act(&router, "2.0.1", "pause").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(paused["state"], "paused");
    assert_eq!(paused["version"], "2.0.1");
    for uri in [
        "/api/desktop/updates/darwin/arm64",
        "/api/desktop/updates/tauri/darwin/aarch64/2.0.1",
    ] {
        assert_eq!(get(&router, uri).await.0, StatusCode::NO_CONTENT, "{uri}");
    }
    assert_eq!(act(&router, "2.0.0", "promote").await.0, StatusCode::OK);
    let (status, _, rollback) =
        get(&router, "/api/desktop/updates/tauri/darwin/aarch64/2.0.1").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rollback["version"], "2.0.0");
    let (_, _, rollback) = get(&router, "/api/desktop/updates/darwin/arm64").await;
    assert_eq!(rollback["name"], "2.0.0");

    // Concurrent promotions serialize and leave exactly one promoted release.
    assert_eq!(
        register(&router, release("3.0.0", &TAURI)).await.0,
        StatusCode::CREATED
    );
    let (first, second) = tokio::join!(
        act(&router, "3.0.0", "promote"),
        act(&router, "2.0.1", "promote")
    );
    assert_eq!((first.0, second.0), (StatusCode::OK, StatusCode::OK));
    let promoted: i64 =
        sqlx::query_scalar("SELECT count(*) FROM desktop_releases WHERE state='promoted'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(promoted, 1);

    // Production promotion waits for the source's migration receipts.
    let production = app(&pool, &[base[0], base[1], ("VERCEL_ENV", "production")]);
    let before = states(&pool).await;
    assert_eq!(
        act(&production, "1.0.0", "promote").await,
        (
            StatusCode::BAD_REQUEST,
            json!({"error": schema_readiness::BLOCKED})
        )
    );
    assert_eq!(states(&pool).await, before);
    let current = before
        .iter()
        .find(|(_, state)| state == "promoted")
        .unwrap()
        .0
        .clone();
    assert_eq!(act(&production, &current, "pause").await.0, StatusCode::OK);
    sqlx::raw_sql("CREATE SCHEMA drizzle; CREATE TABLE drizzle.__drizzle_migrations(id serial PRIMARY KEY, hash text NOT NULL, created_at bigint)")
        .execute(&pool)
        .await
        .unwrap();
    let manifest: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../apps/forge/src/application/operations/migrations.generated.json"
    ))
    .unwrap();
    for entry in &manifest[..manifest.len() - 1] {
        sqlx::query("INSERT INTO drizzle.__drizzle_migrations(hash,created_at) VALUES($1,$2)")
            .bind(entry["hash"].as_str().unwrap())
            .bind(entry["createdAt"].as_i64().unwrap())
            .execute(&pool)
            .await
            .unwrap();
    }
    assert_eq!(
        act(&production, "1.0.0", "promote").await.1,
        json!({"error": schema_readiness::BLOCKED}),
        "the updater-artifact migration receipt is required too"
    );
    let last = manifest.last().unwrap();
    sqlx::query("INSERT INTO drizzle.__drizzle_migrations(hash,created_at) VALUES($1,$2)")
        .bind(last["hash"].as_str().unwrap())
        .bind(last["createdAt"].as_i64().unwrap())
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(act(&production, "1.0.0", "promote").await.0, StatusCode::OK);
    sqlx::raw_sql("DROP SCHEMA drizzle CASCADE")
        .execute(&pool)
        .await
        .unwrap();
}
