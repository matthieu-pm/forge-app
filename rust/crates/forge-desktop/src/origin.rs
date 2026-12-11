//! Origin and URL rules shared with the build script. Keep this module free of
//! crate-internal imports: `build.rs` includes it by path.

use url::Url;

/// Electron's `__FORGE_DESKTOP_APP_ORIGIN__`, fixed at compile time.
pub const APP_ORIGIN_ENV: &str = "FORGE_DESKTOP_APP_ORIGIN";
/// Overrides the development origin, matching the Electron host.
pub const DEV_ORIGIN_ENV: &str = "FORGE_DESKTOP_DEV_ORIGIN";
pub const DEVELOPMENT_ORIGIN: &str = "http://localhost:3000";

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
