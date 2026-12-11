//! The desktop authorization protocol shared with the browser page at
//! `/auth/desktop` and the Rust `/api/auth/electron/*` endpoints. Ported from
//! `apps/forge/electron/shared/desktop-auth-protocol.ts` and the
//! `@better-auth/electron` client (`requestAuth`, `handleDeepLink`, `authenticate`).

use rand::{Rng, RngCore, rngs::OsRng};
use serde_json::Value;
use sha2::{Digest, Sha256};
use url::Url;

use crate::contract::decode_uri_component;

pub const DESKTOP_AUTH_SCHEME: &str = "com.forge.desktop";
pub const DEVELOPMENT_DESKTOP_AUTH_SCHEME: &str = "com.forge.desktop.dev";
/// The `@better-auth/electron` client id the server and browser page expect.
pub const CLIENT_ID: &str = "electron";
const CALLBACK_PATH: &str = "/auth/callback";

/// `resolveDesktopAuthScheme`: packaged builds use the release scheme.
pub fn resolve_scheme(development: bool) -> &'static str {
    if development {
        DEVELOPMENT_DESKTOP_AUTH_SCHEME
    } else {
        DESKTOP_AUTH_SCHEME
    }
}

const BASE64_URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `base64Url.encode` from `@better-auth/utils`, which pads by default.
pub fn base64_url_padded(data: &[u8]) -> String {
    let mut result = String::new();
    let (mut buffer, mut shift) = (0u32, 0u32);
    for byte in data {
        buffer = (buffer << 8) | u32::from(*byte);
        shift += 8;
        while shift >= 6 {
            shift -= 6;
            result.push(BASE64_URL[((buffer >> shift) & 63) as usize] as char);
        }
        buffer &= (1 << shift) - 1;
    }
    if shift > 0 {
        result.push(BASE64_URL[((buffer << (6 - shift)) & 63) as usize] as char);
    }
    while !result.len().is_multiple_of(4) {
        result.push('=');
    }
    result
}

/// `base64Url.decode`: stops at `=`, picks the URL-safe alphabet only when the
/// input contains `-` or `_`, and rejects any other character.
pub fn base64_url_decode(data: &str) -> Option<Vec<u8>> {
    let alphabet = if data.contains(['-', '_']) {
        BASE64_URL
    } else {
        BASE64
    };
    let mut result = Vec::new();
    let (mut buffer, mut bits) = (0u32, 0u32);
    for character in data.chars() {
        if character == '=' {
            break;
        }
        let value = alphabet.iter().position(|c| *c as char == character)? as u32;
        buffer = ((buffer << 6) | value) & 0xffff;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            result.push(((buffer >> bits) & 255) as u8);
        }
    }
    Some(result)
}

/// One PKCE transaction: `state` keys the verifier, as in `requestAuth`.
pub struct Transaction {
    pub state: String,
    pub verifier: String,
    pub challenge: String,
}

impl Transaction {
    pub fn generate() -> Self {
        const ALPHANUMERIC: &[u8] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
        let state = (0..16)
            .map(|_| ALPHANUMERIC[OsRng.gen_range(0..ALPHANUMERIC.len())] as char)
            .collect();
        let mut bytes = [0u8; 32];
        OsRng.fill_bytes(&mut bytes);
        let verifier = base64_url_padded(&bytes);
        let challenge = base64_url_padded(&Sha256::digest(verifier.as_bytes()));
        Self {
            state,
            verifier,
            challenge,
        }
    }
}

/// The browser page that signs in and hands the session to the desktop app.
pub fn authorization_url(
    app_origin: &str,
    scheme: &str,
    state: &str,
    challenge: &str,
) -> Result<Url, url::ParseError> {
    let mut url = Url::parse(app_origin)?.join("/auth/desktop")?;
    url.query_pairs_mut()
        .append_pair("callback_protocol", scheme)
        .append_pair("client_id", CLIENT_ID)
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", state);
    Ok(url)
}

/// `handleDeepLink`: the authorization code from `<scheme>://auth/callback#token=…`.
pub fn callback_token(link: &str, scheme: &str) -> Option<String> {
    let url = Url::parse(link).ok()?;
    if !link.starts_with(&format!("{scheme}:/")) || url.scheme() != scheme {
        return None;
    }
    let host = url.host_str().unwrap_or_default();
    if format!("/{host}{}", url.path()) != CALLBACK_PATH {
        return None;
    }
    url.fragment()?.strip_prefix("token=").map(str::to_string)
}

/// The authorization code's payload, `{ identifier, state }`.
#[derive(Debug, PartialEq)]
pub struct AuthorizationCode {
    pub identifier: Option<Value>,
    pub state: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct MalformedUri;

/// `authenticate`'s decoding. An undecodable payload behaves like a missing
/// state; only a malformed percent escape fails, as `decodeURIComponent` does.
pub fn decode_authorization_code(token: &str) -> Result<AuthorizationCode, MalformedUri> {
    let decoded = decode_uri_component(token).ok_or(MalformedUri)?;
    let payload = base64_url_decode(&decoded)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    Ok(AuthorizationCode {
        identifier: payload
            .as_ref()
            .and_then(|value| value.get("identifier"))
            .cloned(),
        state: payload
            .as_ref()
            .and_then(|value| value.get("state"))
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

#[cfg(test)]
mod tests {
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use serde_json::json;

    use super::*;

    #[test]
    fn pads_base64_url_like_better_auth() {
        assert_eq!(base64_url_padded(b""), "");
        assert_eq!(base64_url_padded(b"f"), "Zg==");
        assert_eq!(base64_url_padded(b"fo"), "Zm8=");
        assert_eq!(base64_url_padded(&[0xfb, 0xff]), "-_8=");
        assert_eq!(base64_url_decode("-_8=").unwrap(), [0xfb, 0xff]);
        assert_eq!(base64_url_decode("Zm8").unwrap(), b"fo");
        assert!(base64_url_decode("Zm8*").is_none());
    }

    #[test]
    fn generates_a_padded_s256_transaction_the_server_verifies() {
        let transaction = Transaction::generate();
        assert_eq!(transaction.state.len(), 16);
        assert!(transaction.state.chars().all(|c| c.is_ascii_alphanumeric()));
        assert_eq!(transaction.verifier.len(), 44);
        assert!(transaction.verifier.ends_with('='));
        // The Rust endpoint compares the unpadded challenge with its own digest.
        assert_eq!(
            transaction.challenge.trim_end_matches('='),
            forge_identity::pkce_challenge(&transaction.verifier)
        );
    }

    #[test]
    fn builds_the_browser_authorization_url() {
        let url =
            authorization_url("https://forge.example", DESKTOP_AUTH_SCHEME, "st", "ch=").unwrap();
        assert_eq!(
            url.as_str(),
            "https://forge.example/auth/desktop?callback_protocol=com.forge.desktop&client_id=electron&code_challenge=ch%3D&code_challenge_method=S256&state=st"
        );
        assert_eq!(resolve_scheme(true), DEVELOPMENT_DESKTOP_AUTH_SCHEME);
        assert_eq!(resolve_scheme(false), DESKTOP_AUTH_SCHEME);
    }

    #[test]
    fn accepts_only_the_callback_route_on_its_own_scheme() {
        let scheme = DESKTOP_AUTH_SCHEME;
        assert_eq!(
            callback_token("com.forge.desktop://auth/callback#token=abc", scheme).as_deref(),
            Some("abc")
        );
        for rejected in [
            "com.forge.desktop.dev://auth/callback#token=abc",
            "com.forge.desktop:/auth/callback#token=abc",
            "com.forge.desktop://auth/other#token=abc",
            "com.forge.desktop://auth/callback?token=abc",
            "com.forge.desktop://auth/callback#code=abc",
            "forge://auth/callback#token=abc",
            "https://auth/callback#token=abc",
        ] {
            assert_eq!(callback_token(rejected, scheme), None, "{rejected}");
        }
    }

    #[test]
    fn decodes_the_authorization_code_payload() {
        let code = URL_SAFE_NO_PAD.encode(json!({"identifier":"id-1","state":"st"}).to_string());
        assert_eq!(
            decode_authorization_code(&code).unwrap(),
            AuthorizationCode {
                identifier: Some(json!("id-1")),
                state: Some("st".into())
            }
        );
        let missing = decode_authorization_code("not*base64").unwrap();
        assert_eq!(missing.state, None);
        assert_eq!(decode_authorization_code("%E0%A4%A"), Err(MalformedUri));
    }
}
