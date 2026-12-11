//! Short-lived operator probes. A denial never reaches a collector, so it
//! cannot initialize a database, storage client or provider.
use super::Fault;
use super::{Env, time, var};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// Deployment-owned probe authority: a SHA-256 token digest and an expiry.
#[derive(Clone, Copy, Default)]
pub struct Authority<'a> {
    pub token_sha256: Option<&'a str>,
    pub expires_at: Option<&'a str>,
}

impl<'a> Authority<'a> {
    pub fn from_env(env: &'a Env, digest: &str, expiry: &str) -> Self {
        Self {
            token_sha256: var(env, digest),
            expires_at: var(env, expiry),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Admission {
    Denied,
    InvalidChallenge,
    Authorized { challenge: String },
}

/// `authorization` and `challenge` are the header values exactly as a Fetch
/// `Headers.get` would return them (repeated headers joined by `", "`).
pub fn admit(
    authorization: Option<&str>,
    challenge: Option<&str>,
    authority: Authority<'_>,
    now: i64,
) -> Admission {
    let expiry = authority.expires_at.and_then(time::parse);
    let digest = authority.token_sha256.unwrap_or("");
    let token = authorization
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|token| {
            token.len() == 43
                && token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        });
    let (Some(expiry), Some(token)) = (expiry, token) else {
        return Admission::Denied;
    };
    if !super::is_hex(digest, 64, false) || expiry <= now {
        return Admission::Denied;
    }
    let expected = hex::decode(digest).unwrap_or_default();
    let actual = Sha256::digest(token.as_bytes());
    // Both sides are 32-byte digests; compare without an early exit.
    let difference = actual
        .iter()
        .zip(expected.iter())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b));
    if difference != 0 {
        return Admission::Denied;
    }
    let challenge = challenge.unwrap_or("");
    if !super::is_hex(challenge, 32, false) {
        return Admission::InvalidChallenge;
    }
    Admission::Authorized {
        challenge: challenge.into(),
    }
}

/// HTTP reply shape for an operator probe. Bodies never contain the
/// collector's error, which may hold connection strings or provider output.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub status: u16,
    pub body: Option<String>,
}

impl Reply {
    pub fn denied() -> Self {
        Self {
            status: 404,
            body: None,
        }
    }
    pub fn invalid_challenge() -> Self {
        Self {
            status: 400,
            body: Some(json!({"error":"Invalid challenge"}).to_string()),
        }
    }
    pub fn failed() -> Self {
        Self {
            status: 503,
            body: Some(r#"{"error":"Environment check failed"}"#.into()),
        }
    }
    pub fn collected(result: Result<Value, Fault>) -> Self {
        match result {
            Ok(value) => Self {
                status: 200,
                body: Some(crate::canonical::javascript_stringify(&value)),
            },
            Err(Fault) => Self::failed(),
        }
    }
}

/// `handleEnvironmentCheck`: authorize, then run the collector exactly once.
pub async fn handle<F, Fut>(
    authorization: Option<&str>,
    challenge: Option<&str>,
    authority: Authority<'_>,
    now: i64,
    collect: F,
) -> Reply
where
    F: FnOnce(String) -> Fut,
    Fut: Future<Output = Result<Value, Fault>>,
{
    match admit(authorization, challenge, authority, now) {
        Admission::Denied => Reply::denied(),
        Admission::InvalidChallenge => Reply::invalid_challenge(),
        Admission::Authorized { challenge } => Reply::collected(collect(challenge).await),
    }
}
