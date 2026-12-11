//! Desktop release registration, promotion, pause and update feeds, ported
//! from the source's `desktop-release-service.server.ts`. The Electron
//! (Squirrel.Mac) feed is unchanged; Tauri clients read signed updater bundles.
use chrono::{DateTime, Utc};
use forge_core::desktop_releases::{self as contract, Architecture, Kind, Registration};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

/// Serializes registration, promotion and pause so the one-promoted index and
/// draft-only registration are decided under a single writer.
const LOCK: i64 = 2026121101;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// A user-facing rejection with the source's message.
    Rejected(String),
    Failed,
}

impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::Failed
    }
}

fn rejected(message: impl Into<String>) -> Error {
    Error::Rejected(message.into())
}

#[derive(Debug, PartialEq, Eq)]
pub struct ReleaseState {
    pub id: Uuid,
    pub version: String,
    pub state: String,
}

impl ReleaseState {
    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "version": self.version, "state": self.state})
    }
}

#[derive(Debug, Clone)]
pub struct PromotedArtifact {
    pub architecture: String,
    pub kind: String,
    pub url: String,
    pub sha256: String,
    pub size_bytes: i64,
    pub signature: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Promoted {
    pub id: Uuid,
    pub version: String,
    pub release_notes: String,
    pub promoted_at: DateTime<Utc>,
    pub artifacts: Vec<PromotedArtifact>,
}

/// `Date.prototype.toISOString`, which truncates to milliseconds.
pub fn iso(at: DateTime<Utc>) -> String {
    at.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

impl Promoted {
    /// The public promoted-release read. Updater signatures stay out of it.
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "version": self.version,
            "releaseNotes": self.release_notes,
            "promotedAt": iso(self.promoted_at),
            "artifacts": self.artifacts.iter().map(|a| json!({
                "architecture": a.architecture,
                "kind": a.kind,
                "url": a.url,
                "sha256": a.sha256,
                "sizeBytes": a.size_bytes,
            })).collect::<Vec<_>>(),
        })
    }

    fn artifact(&self, architecture: Architecture, kind: Kind) -> Option<&PromotedArtifact> {
        self.artifacts
            .iter()
            .find(|a| a.architecture == architecture.as_str() && a.kind == kind.as_str())
    }
}

async fn lock(tx: &mut Transaction<'_, Postgres>) -> Result<(), Error> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(LOCK)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Registers immutable artifacts on a draft release. Unlike the source, the
/// release row and its artifacts commit together or not at all.
pub async fn register(
    pool: &PgPool,
    input: &Registration,
    download_origin: Option<&str>,
) -> Result<ReleaseState, Error> {
    let prefix = format!("desktop/v{}/darwin/", input.version);
    if input
        .artifacts
        .iter()
        .any(|a| !a.object_key.starts_with(&prefix))
    {
        return Err(rejected(
            "Every artifact key must match the registered version.",
        ));
    }
    let mut tx = pool.begin().await?;
    lock(&mut tx).await?;
    sqlx::query(
        "INSERT INTO desktop_releases(version,state,release_notes) VALUES($1,'draft',$2) ON CONFLICT (version) DO NOTHING",
    )
    .bind(&input.version)
    .bind(&input.release_notes)
    .execute(&mut *tx)
    .await?;
    let (id, version, state): (Uuid, String, String) =
        sqlx::query_as("SELECT id,version,state FROM desktop_releases WHERE version=$1 FOR UPDATE")
            .bind(&input.version)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| rejected("The desktop release could not be registered."))?;
    if state != "draft" {
        return Err(rejected(
            "Only draft releases accept artifact registration.",
        ));
    }
    for artifact in &input.artifacts {
        let existing: Option<(String, String, i64)> = sqlx::query_as(
            "SELECT object_key,sha256,size_bytes FROM desktop_release_artifacts WHERE release_id=$1 AND platform='darwin' AND architecture=$2 AND kind=$3",
        )
        .bind(id)
        .bind(artifact.architecture.as_str())
        .bind(artifact.kind.as_str())
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((object_key, sha256, size_bytes)) = existing {
            if object_key != artifact.object_key
                || sha256 != artifact.sha256
                || size_bytes != artifact.size_bytes
            {
                return Err(rejected(
                    "An immutable desktop artifact was registered with different metadata.",
                ));
            }
            continue;
        }
        let url = contract::public_artifact_url(download_origin, &artifact.object_key)
            .map_err(rejected)?;
        sqlx::query(
            "INSERT INTO desktop_release_artifacts(release_id,platform,architecture,kind,object_key,public_url,sha256,size_bytes,notarization_ref,updater_signature) VALUES($1,'darwin',$2,$3,$4,$5,$6,$7,$8,$9)",
        )
        .bind(id)
        .bind(artifact.architecture.as_str())
        .bind(artifact.kind.as_str())
        .bind(&artifact.object_key)
        .bind(url)
        .bind(&artifact.sha256)
        .bind(artifact.size_bytes)
        .bind(&artifact.notarization_ref)
        .bind(&artifact.signature)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(ReleaseState { id, version, state })
}

/// Promotes a complete draft, paused or superseded release and supersedes the
/// current one. Re-promoting an earlier release is the rollback path.
pub async fn promote(pool: &PgPool, version: &str) -> Result<ReleaseState, Error> {
    let mut tx = pool.begin().await?;
    lock(&mut tx).await?;
    let (id, version, state): (Uuid, String, String) =
        sqlx::query_as("SELECT id,version,state FROM desktop_releases WHERE version=$1 FOR UPDATE")
            .bind(version)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| rejected("Desktop release not found."))?;
    if !matches!(state.as_str(), "draft" | "paused" | "superseded") {
        return Err(rejected(
            "Only a draft, paused, or superseded release can be promoted.",
        ));
    }
    let identities: Vec<String> = sqlx::query_scalar(
        "SELECT architecture||':'||kind FROM desktop_release_artifacts WHERE release_id=$1",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    if let Some(missing) = contract::missing_identity(&identities) {
        return Err(rejected(format!("Desktop release is missing {missing}.")));
    }
    sqlx::query("UPDATE desktop_releases SET state='superseded' WHERE state='promoted'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE desktop_releases SET state='promoted',promoted_at=now() WHERE id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(ReleaseState {
        id,
        version,
        state: "promoted".into(),
    })
}

/// Stops every update feed from offering the promoted release. No earlier
/// release is restored; the operator promotes a fallback explicitly.
pub async fn pause(pool: &PgPool, version: &str) -> Result<ReleaseState, Error> {
    let mut tx = pool.begin().await?;
    lock(&mut tx).await?;
    let paused: Option<(Uuid, String)> = sqlx::query_as(
        "UPDATE desktop_releases SET state='paused' WHERE version=$1 AND state='promoted' RETURNING id,version",
    )
    .bind(version)
    .fetch_optional(&mut *tx)
    .await?;
    let (id, version) =
        paused.ok_or_else(|| rejected("The promoted desktop release was not found."))?;
    tx.commit().await?;
    Ok(ReleaseState {
        id,
        version,
        state: "paused".into(),
    })
}

#[derive(sqlx::FromRow)]
struct ReleaseRow {
    id: Uuid,
    version: String,
    release_notes: String,
    created_at: DateTime<Utc>,
    promoted_at: Option<DateTime<Utc>>,
}

/// The promoted release with its artifacts ordered by architecture and kind.
pub async fn promoted(pool: &PgPool) -> Result<Option<Promoted>, Error> {
    let release: Option<ReleaseRow> =
        sqlx::query_as(
            "SELECT id,version,release_notes,created_at,promoted_at FROM desktop_releases WHERE state='promoted' ORDER BY promoted_at DESC LIMIT 1",
        )
        .fetch_optional(pool)
        .await?;
    let Some(ReleaseRow {
        id,
        version,
        release_notes,
        created_at,
        promoted_at,
    }) = release
    else {
        return Ok(None);
    };
    let rows: Vec<(String, String, String, String, i64, Option<String>)> = sqlx::query_as(
        "SELECT architecture,kind,public_url,sha256,size_bytes,updater_signature FROM desktop_release_artifacts WHERE release_id=$1 ORDER BY architecture,kind",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;
    Ok(Some(Promoted {
        id,
        version,
        release_notes,
        promoted_at: promoted_at.unwrap_or(created_at),
        artifacts: rows
            .into_iter()
            .map(
                |(architecture, kind, url, sha256, size_bytes, signature)| PromotedArtifact {
                    architecture,
                    kind,
                    url,
                    sha256,
                    size_bytes,
                    signature,
                },
            )
            .collect(),
    }))
}

/// Squirrel.Mac's JSON feed body for an Electron client, or `None` for 204.
/// Squirrel does not compare versions, so the promoted zip is always offered.
pub async fn electron_update(
    pool: &PgPool,
    architecture: Architecture,
) -> Result<Option<Value>, Error> {
    let Some(release) = promoted(pool).await? else {
        return Ok(None);
    };
    Ok(release.artifact(architecture, Kind::Zip).map(|artifact| {
        json!({
            "url": artifact.url,
            "name": release.version,
            "notes": release.release_notes,
            "pub_date": iso(release.promoted_at),
        })
    }))
}

/// Tauri's dynamic updater body, or `None` for 204. Any promoted version other
/// than the client's is offered, so promoting a fallback rolls clients back.
pub async fn tauri_update(
    pool: &PgPool,
    architecture: Architecture,
    current_version: &str,
) -> Result<Option<Value>, Error> {
    let Some(release) = promoted(pool).await? else {
        return Ok(None);
    };
    if release.version == current_version {
        return Ok(None);
    }
    Ok(release
        .artifact(architecture, Kind::TarGz)
        .and_then(|artifact| {
            let signature = artifact.signature.as_ref()?;
            Some(json!({
                "version": release.version,
                "notes": release.release_notes,
                "pub_date": iso(release.promoted_at),
                "url": artifact.url,
                "signature": signature,
            }))
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_matches_javascript_millisecond_truncation() {
        let at = DateTime::parse_from_rfc3339("2026-12-11T09:08:07.123987Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(iso(at), "2026-12-11T09:08:07.123Z");
        let whole = DateTime::parse_from_rfc3339("2026-12-11T09:08:07Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(iso(whole), "2026-12-11T09:08:07.000Z");
    }
}
