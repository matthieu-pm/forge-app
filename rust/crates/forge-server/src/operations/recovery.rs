//! `/api/internal/recovery-key-export`: an RSA-OAEP envelope of the recovery
//! keys for the operator's configured public key, plus a non-secret
//! attestation. Key material never reaches a log, error or response in clear.
use super::{Settings, denied, probe, reply};
use crate::state::AppState;
use axum::{
    extract::{Request, State},
    response::Response,
};
use base64::Engine;
use forge_core::operations::Fault;
use forge_core::{
    canonical::javascript_stringify,
    journal::JournalSource,
    operations::{Env, check::Authority, is_hex, monitor, time},
};
use forge_identity::model_vault::Vault;
use rsa::{
    Oaep, RsaPublicKey,
    pkcs1::DecodeRsaPublicKey,
    pkcs8::{DecodePublicKey, EncodePublicKey},
    traits::PublicKeyParts,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};

pub const CAPSULE_LABEL: &str = "forge-recovery-key-capsule-v1";

fn encoded_key(value: Option<&str>) -> Result<&str, Fault> {
    value
        .filter(|v| {
            v.len() == 44
                && v.ends_with('=')
                && v[..43]
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
        })
        .ok_or(Fault)
}

/// The recipient key is server configuration (SPKI or PKCS#1 PEM), at least
/// 3072-bit RSA.
pub fn public_key(pem: &str) -> Result<RsaPublicKey, Fault> {
    let key = RsaPublicKey::from_public_key_pem(pem.trim())
        .or_else(|_| RsaPublicKey::from_pkcs1_pem(pem.trim()))
        .map_err(|_| Fault)?;
    if key.n().bits() < 3072 {
        return Err(Fault);
    }
    Ok(key)
}

/// SHA-256 of the SPKI DER encoding.
pub fn fingerprint(key: &RsaPublicKey) -> Result<String, Fault> {
    let der = key.to_public_key_der().map_err(|_| Fault)?;
    Ok(hex::encode(Sha256::digest(der.as_bytes())))
}

pub struct Coverage {
    pub fingerprint: String,
    pub model: usize,
    pub meeting: usize,
}

/// `verifyCredentialCoverage`: every stored credential must open under the
/// exported key before it is exported.
pub async fn credential_coverage(
    transaction: &mut Transaction<'_, Postgres>,
    key: &str,
) -> Result<Coverage, Fault> {
    let model: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT id::text,workspace_id::text,secret_reference FROM public.model_connections WHERE secret_reference IS NOT NULL ORDER BY id",
    )
    .fetch_all(&mut **transaction)
    .await
    .map_err(|_| Fault)?;
    let meeting: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT id::text,workspace_id::text,secret FROM public.call_connections WHERE secret IS NOT NULL ORDER BY id",
    )
    .fetch_all(&mut **transaction)
    .await
    .map_err(|_| Fault)?;
    let rows = |rows: &[(String, String, String)], field: &str| -> Value {
        rows.iter()
            .map(|(id, workspace, secret)| {
                let mut row = serde_json::Map::new();
                row.insert("id".into(), json!(id));
                row.insert("workspace_id".into(), json!(workspace));
                row.insert(field.into(), json!(secret));
                Value::Object(row)
            })
            .collect()
    };
    let fingerprint = hex::encode(Sha256::digest(
        javascript_stringify(&json!({
            "model": rows(&model, "secret_reference"),
            "meeting": rows(&meeting, "secret"),
        }))
        .as_bytes(),
    ));
    let vault = Vault::new(key).map_err(|_| Fault)?;
    let readable = model
        .iter()
        .all(|(id, workspace, secret)| vault.open(secret, &format!("{workspace}:{id}")).is_ok())
        && meeting.iter().all(|(id, workspace, secret)| {
            vault
                .open(secret, &format!("meeting:{workspace}:{id}"))
                .is_ok()
        });
    if !readable {
        return Err(Fault);
    }
    Ok(Coverage {
        fingerprint,
        model: model.len(),
        meeting: meeting.len(),
    })
}

/// `collectRecoveryKeyCapsule`.
pub async fn collect(
    env: &Env,
    now: i64,
    transaction: &mut Transaction<'_, Postgres>,
    challenge: &str,
) -> Result<Value, Fault> {
    let var = |k: &str| env.get(k).map(String::as_str);
    let kek = encoded_key(var("FORGE_MODEL_CREDENTIAL_KEK"))?;
    let signing = encoded_key(var("FORGE_RECOVERY_JOURNAL_SIGNING_KEY"))?;
    let key = public_key(var("FORGE_RECOVERY_PUBLIC_KEY").unwrap_or(""))?;
    let (database, branch): (String, Option<String>) = sqlx::query_as(
        "SELECT current_database()::text AS database,current_setting('neon.branch_id',true) AS branch",
    )
    .fetch_one(&mut **transaction)
    .await
    .map_err(|_| Fault)?;
    let coverage = credential_coverage(transaction, kek).await?;
    let host =
        monitor::hostname(&url::Url::parse(var("DATABASE_URL").ok_or(Fault)?).map_err(|_| Fault)?)
            .replacen("-pooler.", ".", 1);
    let source = JournalSource {
        branch_id: branch.ok_or(Fault)?,
        host,
        database,
        store_id: var("BLOB_STORE_ID").ok_or(Fault)?.to_owned(),
    };
    source.validate().map_err(|_| Fault)?;
    let plaintext = javascript_stringify(&json!({
        "version": 1,
        "modelCredentialKek": kek,
        "journalSigningKey": signing,
    }));
    let encrypted = key
        .encrypt(
            &mut rand::thread_rng(),
            Oaep::new_with_label::<Sha256, _>(CAPSULE_LABEL),
            plaintext.as_bytes(),
        )
        .map_err(|_| Fault)?;
    let encrypted = base64::engine::general_purpose::STANDARD.encode(encrypted);
    let revision = var("FORGE_SOURCE_REVISION")
        .or(var("VERCEL_GIT_COMMIT_SHA"))
        .filter(|r| is_hex(r, 40, false))
        .ok_or(Fault)?;
    if encrypted.len() > 4096 {
        return Err(Fault);
    }
    Ok(json!({
        "version": 1,
        "source": source,
        "sourceRevision": revision,
        "createdAt": time::iso(now),
        "challenge": challenge,
        "publicKeyFingerprint": fingerprint(&key)?,
        "credentialFingerprint": coverage.fingerprint,
        "credentialCounts": {"model": coverage.model, "meeting": coverage.meeting},
        "encryptedKeys": encrypted,
    }))
}

/// Deployment-only authority bounded to one hour; a disabled probe never
/// touches the database.
pub fn authority(env: &Env, now: i64) -> Authority<'_> {
    let expiry = env
        .get("FORGE_RECOVERY_KEY_EXPORT_EXPIRES_AT")
        .and_then(|e| time::parse(e));
    let enabled = expiry.is_some_and(|e| e <= now + 3_600_000);
    Authority {
        token_sha256: if enabled {
            env.get("FORGE_RECOVERY_KEY_EXPORT_TOKEN_SHA256")
                .map(String::as_str)
        } else {
            None
        },
        expires_at: env
            .get("FORGE_RECOVERY_KEY_EXPORT_EXPIRES_AT")
            .map(String::as_str),
    }
}

async fn export(
    settings: &Settings,
    pool: Option<sqlx::PgPool>,
    challenge: String,
) -> Result<Value, Fault> {
    let pool = pool.ok_or(Fault)?;
    let mut transaction = pool.begin().await.map_err(|_| Fault)?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *transaction)
        .await
        .map_err(|_| Fault)?;
    // Dropping an uncommitted transaction rolls it back.
    let capsule = collect(&settings.env, settings.now(), &mut transaction, &challenge).await?;
    transaction.commit().await.map_err(|_| Fault)?;
    Ok(capsule)
}

pub async fn route(State(state): State<AppState>, request: Request) -> Response {
    let Some(settings) = super::settings(&state) else {
        return denied();
    };
    let now = settings.now();
    let pool = state.pool.as_ref().map(|db| db.pool().clone());
    reply(
        probe(
            request.headers(),
            authority(&settings.env, now),
            now,
            |challenge| export(&settings, pool, challenge),
        )
        .await,
    )
}
