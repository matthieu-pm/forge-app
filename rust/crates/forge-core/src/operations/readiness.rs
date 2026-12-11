//! Public health replies are fixed codes. Driver/configuration errors never
//! reach a response body.
use super::Fault;
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    Alive,
    Ready,
    ConfigurationInvalid,
    DatabaseUnavailable,
    SchemaNotReady,
    RuntimeUnavailable,
    StorageUnavailable,
}

impl Code {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Alive => "ALIVE",
            Self::Ready => "READY",
            Self::ConfigurationInvalid => "CONFIGURATION_INVALID",
            Self::DatabaseUnavailable => "DATABASE_UNAVAILABLE",
            Self::SchemaNotReady => "SCHEMA_NOT_READY",
            Self::RuntimeUnavailable => "RUNTIME_UNAVAILABLE",
            Self::StorageUnavailable => "STORAGE_UNAVAILABLE",
        }
    }
    pub fn healthy(self) -> bool {
        matches!(self, Self::Alive | Self::Ready)
    }
    pub fn status(self) -> u16 {
        if self.healthy() { 200 } else { 503 }
    }
    pub fn body(self) -> Value {
        json!({"status": if self.healthy() { "ok" } else { "unhealthy" }, "code": self.as_str()})
    }
}

pub type Check<'a> = std::pin::Pin<Box<dyn Future<Output = Result<bool, Fault>> + Send + 'a>>;

/// Ordered readiness boundaries. Absent optional checks are skipped.
#[derive(Default)]
pub struct Checks<'a> {
    pub configuration: Option<Box<dyn FnOnce() -> Check<'a> + Send + 'a>>,
    pub database: Option<Box<dyn FnOnce() -> Check<'a> + Send + 'a>>,
    pub schema: Option<Box<dyn FnOnce() -> Check<'a> + Send + 'a>>,
    pub runtime: Option<Box<dyn FnOnce() -> Check<'a> + Send + 'a>>,
    pub storage: Option<Box<dyn FnOnce() -> Check<'a> + Send + 'a>>,
}

pub fn check<'a, F, Fut>(f: F) -> Option<Box<dyn FnOnce() -> Check<'a> + Send + 'a>>
where
    F: FnOnce() -> Fut + Send + 'a,
    Fut: Future<Output = Result<bool, Fault>> + Send + 'a,
{
    Some(Box::new(move || Box::pin(f())))
}

/// Each deadline includes lazy dependency initialization, not just I/O. The
/// first failing boundary wins and later checks are not started.
pub async fn code(checks: Checks<'_>, timeout: Duration) -> Code {
    let sequence = [
        (checks.configuration, Code::ConfigurationInvalid),
        (checks.database, Code::DatabaseUnavailable),
        (checks.schema, Code::SchemaNotReady),
        (checks.runtime, Code::RuntimeUnavailable),
        (checks.storage, Code::StorageUnavailable),
    ];
    for (check, failure) in sequence {
        let Some(check) = check else { continue };
        match tokio::time::timeout(timeout, check()).await {
            Ok(Ok(true)) => {}
            _ => return failure,
        }
    }
    Code::Ready
}

pub const DEFAULT_TIMEOUT: Duration = Duration::from_millis(5_000);

/// Agent flags historically accept several spellings for "off".
pub fn disabled(value: Option<&str>) -> bool {
    value.is_some_and(|v| {
        ["false", "0", "off", "no"].contains(&crate::text::trim(&v.to_lowercase()))
    })
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Migration {
    pub hash: String,
    pub created_at: i64,
}

/// The built readiness contract: the reference migration journal manifest.
pub fn manifest() -> &'static [Migration] {
    static MANIFEST: std::sync::LazyLock<Vec<Migration>> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!(
            "../../../../../apps/forge/src/application/operations/migrations.generated.json"
        ))
        .expect("reviewed migration manifest")
    });
    &MANIFEST
}

/// A newer expanded schema remains compatible with the prior release. Missing,
/// reordered or edited required receipts are never accepted by a count alone.
pub fn schema_ready(rows: &[(Option<String>, Option<f64>)]) -> bool {
    let manifest = manifest();
    rows.len() >= manifest.len()
        && manifest.iter().zip(rows).all(|(entry, (hash, created))| {
            hash.as_deref() == Some(entry.hash.as_str())
                && *created == Some(entry.created_at as f64)
        })
}
