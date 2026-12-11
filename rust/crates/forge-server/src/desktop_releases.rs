//! Desktop release operator routes and update feeds, ported from the source's
//! `desktop-release-handler.server.ts` and `api/desktop/updates/darwin/$arch.ts`.
//! Electron clients keep the Squirrel feed; Tauri clients use their own.
use crate::state::AppState;
use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use forge_core::desktop_releases::{self as contract, Architecture};
use forge_store::{
    desktop_releases::{self as store, Error},
    schema_readiness,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use subtle::ConstantTimeEq;

#[derive(Clone, Default)]
pub struct Settings {
    secret: String,
    download_origin: Option<String>,
    production: bool,
}

impl Settings {
    /// `FORGE_DESKTOP_RELEASE_API_SECRET` protects the operator routes;
    /// `VERCEL_ENV=production` turns on the migration-receipt preflight.
    pub fn configured(env: &HashMap<String, String>) -> Self {
        Self {
            secret: env
                .get("FORGE_DESKTOP_RELEASE_API_SECRET")
                .map(|v| forge_core::text::trim(v).to_owned())
                .unwrap_or_default(),
            download_origin: env.get("FORGE_DESKTOP_DOWNLOAD_ORIGIN").cloned(),
            production: env.get("VERCEL_ENV").map(String::as_str) == Some("production"),
        }
    }

    fn authorized(&self, headers: &HeaderMap) -> bool {
        let values: Vec<&str> = headers
            .get_all(header::AUTHORIZATION)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .collect();
        let authorization = values.join(", ");
        let provided = authorization
            .strip_prefix("Bearer ")
            .map(forge_core::text::trim)
            .unwrap_or("");
        !self.secret.is_empty()
            && !provided.is_empty()
            && bool::from(
                Sha256::digest(self.secret.as_bytes()).ct_eq(&Sha256::digest(provided.as_bytes())),
            )
    }
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({"error": message}))).into_response()
}

fn unauthorized() -> Response {
    error(StatusCode::UNAUTHORIZED, "Unauthorized.")
}

fn rejected(message: &str) -> Response {
    error(StatusCode::BAD_REQUEST, message)
}

fn failure(result: Error) -> Response {
    match result {
        Error::Rejected(message) => rejected(&message),
        Error::Failed => rejected("Desktop release request failed."),
    }
}

fn operator<'a>(state: &'a AppState, headers: &HeaderMap) -> Result<&'a Settings, Response> {
    state
        .desktop_releases
        .as_deref()
        .filter(|s| s.authorized(headers))
        .ok_or_else(unauthorized)
}

fn database(state: &AppState) -> Result<&sqlx::PgPool, Response> {
    state
        .pool
        .as_ref()
        .map(|db| db.pool())
        .ok_or_else(|| failure(Error::Failed))
}

/// POST /api/internal/desktop/releases
pub(crate) async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let settings = match operator(&state, &headers) {
        Ok(settings) => settings,
        Err(response) => return response,
    };
    let Ok(value) = serde_json::from_slice::<Value>(&body) else {
        return rejected(contract::INVALID_MESSAGE);
    };
    let input = match contract::parse_registration(&value) {
        Ok(input) => input,
        Err(message) => return rejected(message),
    };
    let pool = match database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    match store::register(pool, &input, settings.download_origin.as_deref()).await {
        Ok(release) => (StatusCode::CREATED, Json(release.to_json())).into_response(),
        Err(e) => failure(e),
    }
}

/// POST /api/internal/desktop/releases/{version}/promote
///
/// In production, promotion also requires the database to hold every
/// migration receipt this source requires, as the build preflight does.
pub(crate) async fn promote(
    State(state): State<AppState>,
    Path(version): Path<String>,
    headers: HeaderMap,
) -> Response {
    let settings = match operator(&state, &headers) {
        Ok(settings) => settings,
        Err(response) => return response,
    };
    let version = match contract::parse_version(&version) {
        Ok(version) => version,
        Err(message) => return rejected(message),
    };
    let pool = match database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    if settings.production && !schema_readiness::schema_is_ready(pool).await {
        return rejected(schema_readiness::BLOCKED);
    }
    match store::promote(pool, version).await {
        Ok(release) => Json(release.to_json()).into_response(),
        Err(e) => failure(e),
    }
}

/// POST /api/internal/desktop/releases/{version}/pause
///
/// Pausing is the emergency stop, so it never waits on the schema preflight.
pub(crate) async fn pause(
    State(state): State<AppState>,
    Path(version): Path<String>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = operator(&state, &headers) {
        return response;
    }
    let version = match contract::parse_version(&version) {
        Ok(version) => version,
        Err(message) => return rejected(message),
    };
    let pool = match database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    match store::pause(pool, version).await {
        Ok(release) => Json(release.to_json()).into_response(),
        Err(e) => failure(e),
    }
}

fn unsupported_architecture() -> Response {
    error(StatusCode::NOT_FOUND, "Unsupported architecture.")
}

fn feed(result: Result<Option<Value>, Error>) -> Response {
    match result {
        Ok(None) => StatusCode::NO_CONTENT.into_response(),
        Ok(Some(update)) => ([(header::CACHE_CONTROL, "no-store")], Json(update)).into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            [(header::CACHE_CONTROL, "no-store")],
        )
            .into_response(),
    }
}

/// GET /api/desktop/updates/darwin/{arch}: the Squirrel.Mac feed that
/// Electron clients in the field poll. Its contract must not change.
pub(crate) async fn electron_feed(
    State(state): State<AppState>,
    Path(arch): Path<String>,
) -> Response {
    let Some(architecture) = Architecture::from_electron(&arch) else {
        return unsupported_architecture();
    };
    let Some(db) = state.pool.as_ref() else {
        return feed(Err(Error::Failed));
    };
    feed(store::electron_update(db.pool(), architecture).await)
}

/// GET /api/desktop/updates/tauri/darwin/{arch}/{current_version}: the Tauri
/// updater endpoint, templated as `.../{{arch}}/{{current_version}}`.
pub(crate) async fn tauri_feed(
    State(state): State<AppState>,
    Path((arch, current_version)): Path<(String, String)>,
) -> Response {
    let Some(architecture) = Architecture::from_tauri(&arch) else {
        return unsupported_architecture();
    };
    if let Err(message) = contract::parse_version(&current_version) {
        return rejected(message);
    }
    let Some(db) = state.pool.as_ref() else {
        return feed(Err(Error::Failed));
    };
    feed(store::tauri_update(db.pool(), architecture, &current_version).await)
}
