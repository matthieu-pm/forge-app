//! Origin and URL rules shared with the build script. Keep this module free of
//! crate-internal imports: `build.rs` includes it by path.

use url::Url;

/// Electron's `__FORGE_DESKTOP_APP_ORIGIN__`, fixed at compile time.
pub const APP_ORIGIN_ENV: &str = "FORGE_DESKTOP_APP_ORIGIN";
/// Overrides the development origin, matching the Electron host.
pub const DEV_ORIGIN_ENV: &str = "FORGE_DESKTOP_DEV_ORIGIN";
pub const DEVELOPMENT_ORIGIN: &str = "http://localhost:3000";
/// Electron's `__FORGE_DESKTOP_UPDATE_BASE_URL__`: the base of the update feeds,
/// fixed at compile time. Unset, the packaged app never checks for updates.
pub const UPDATE_BASE_URL_ENV: &str = "FORGE_DESKTOP_UPDATE_BASE_URL";
/// The minisign public key (as `tauri signer generate` prints it) that every
/// updater bundle must be signed with. Required with an update base URL.
pub const UPDATER_PUBKEY_ENV: &str = "FORGE_DESKTOP_UPDATER_PUBKEY";

/// Accepts only an exact HTTPS origin, as the packaged Electron app does.
pub fn validate_app_origin(value: &str) -> Result<String, String> {
    let error = || "The packaged Forge desktop app must use an HTTPS origin.".to_string();
    let url = Url::parse(value).map_err(|_| error())?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
        || url.host_str().is_none()
    {
        return Err(error());
    }
    Ok(url.origin().ascii_serialization())
}

/// Accepts an HTTPS update base and strips one trailing slash.
pub fn validate_update_base_url(value: &str) -> Result<String, String> {
    let error = || "The Forge update service must use a safe HTTPS base URL.".to_string();
    let url = Url::parse(value).map_err(|_| error())?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(error());
    }
    let serialized = url.to_string();
    Ok(serialized
        .strip_suffix('/')
        .map(str::to_string)
        .unwrap_or(serialized))
}

/// Normalizes a development origin (any scheme the developer chose) to its origin.
pub fn normalize_development_origin(value: &str) -> Result<String, String> {
    let url = Url::parse(value).map_err(|_| format!("Invalid development origin: {value}"))?;
    let origin = url.origin();
    if !origin.is_tuple() {
        return Err(format!("Invalid development origin: {value}"));
    }
    Ok(origin.ascii_serialization())
}

/// Checks the compile-time updater settings as a pair: both unset disables
/// updates; an update base URL needs a well-formed minisign public key.
pub fn validate_updater_settings(
    base_url: Option<&str>,
    pubkey: Option<&str>,
) -> Result<Option<(String, String)>, String> {
    let base_url = base_url.map(str::trim).filter(|value| !value.is_empty());
    let pubkey = pubkey.map(str::trim).filter(|value| !value.is_empty());
    match (base_url, pubkey) {
        (None, None) => Ok(None),
        (None, Some(_)) => Err(format!(
            "{UPDATER_PUBKEY_ENV} is set without {UPDATE_BASE_URL_ENV}."
        )),
        (Some(_), None) => Err(format!(
            "{UPDATE_BASE_URL_ENV} needs {UPDATER_PUBKEY_ENV} to verify updates."
        )),
        (Some(base_url), Some(pubkey)) => {
            let base_url = validate_update_base_url(base_url)?;
            if !is_minisign_public_key(pubkey) {
                return Err(format!(
                    "{UPDATER_PUBKEY_ENV} must be a minisign public key from `tauri signer generate`."
                ));
            }
            Ok(Some((base_url, pubkey.to_string())))
        }
    }
}

/// Tauri's key format: base64 of the two-line minisign `.pub` file, whose key
/// line is base64 of `Ed`, an 8-byte key id and a 32-byte Ed25519 key.
fn is_minisign_public_key(value: &str) -> bool {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    let Ok(file) = STANDARD.decode(value) else {
        return false;
    };
    let Ok(file) = String::from_utf8(file) else {
        return false;
    };
    let mut lines = file.lines();
    let (Some(comment), Some(key)) = (lines.next(), lines.next()) else {
        return false;
    };
    comment.starts_with("untrusted comment:")
        && STANDARD
            .decode(key.trim())
            .is_ok_and(|key| key.len() == 42 && key.starts_with(b"Ed"))
}
