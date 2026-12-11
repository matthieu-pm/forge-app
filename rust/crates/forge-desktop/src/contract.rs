//! Input validation for the desktop bridge, ported from
//! `apps/forge/electron/shared/bridge-contract.ts`. Every command validates its
//! untrusted renderer input here before any native effect runs.
//!
//! Lengths follow JavaScript (UTF-16 code units) and trimming follows
//! `String.prototype.trim`, so limits match the zod schemas exactly.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::bridge::BridgeError;

/// Top-level route segments the renderer may open, navigate or deep-link to.
pub const ALLOWED_ROUTE_ROOTS: &[&str] = &[
    "agent",
    "forge",
    "inbox",
    "login",
    "my-issues",
    "onboarding",
    "settings",
    "signup",
    "teams",
    "workspace",
];

const MAX_ATTACHMENT_BYTES: u64 = 5 * 1024 * 1024;
const MAX_TURN_ATTACHMENT_BYTES: u64 = 20 * 1024 * 1024;
const MAX_TOOL_OUTPUT_BYTES: usize = 128 * 1024;

static UUID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        "^([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[1-8][0-9a-fA-F]{3}-[89abAB][0-9a-fA-F]{3}-[0-9a-fA-F]{12}|00000000-0000-0000-0000-000000000000|ffffffff-ffff-ffff-ffff-ffffffffffff)$",
    )
    .expect("valid uuid pattern")
});
static BASE64: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("(?i)^[a-z0-9+/]*={0,2}$").expect("valid base64 pattern"));

fn invalid(message: impl Into<String>) -> BridgeError {
    BridgeError::Invalid(message.into())
}

pub fn js_length(value: &str) -> usize {
    value.encode_utf16().count()
}

/// `String.prototype.slice(0, max)` in UTF-16 units. A surrogate pair cut in
/// half is dropped, since Rust strings cannot hold a lone surrogate.
pub fn js_truncate(value: &str, max: usize) -> String {
    let mut units = 0;
    let mut end = 0;
    for (index, character) in value.char_indices() {
        units += character.len_utf16();
        if units > max {
            break;
        }
        end = index + character.len_utf8();
    }
    value[..end].to_string()
}

fn is_js_whitespace(character: char) -> bool {
    matches!(
        character,
        '\u{0009}'
            | '\u{000A}'
            | '\u{000B}'
            | '\u{000C}'
            | '\u{000D}'
            | '\u{0020}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

pub fn js_trim(value: &str) -> &str {
    value.trim_matches(is_js_whitespace)
}

/// Strict `decodeURIComponent`: malformed escapes or invalid UTF-8 fail.
pub fn decode_uri_component(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes
                .get(index + 1)
                .and_then(|b| (*b as char).to_digit(16))?;
            let low = bytes
                .get(index + 2)
                .and_then(|b| (*b as char).to_digit(16))?;
            output.push((high * 16 + low) as u8);
            index += 3;
        } else {
            output.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(output).ok()
}

pub fn is_uuid(value: &str) -> bool {
    UUID.is_match(value)
}

fn as_string<'a>(value: &'a Value, field: &str) -> Result<&'a str, BridgeError> {
    value
        .as_str()
        .ok_or_else(|| invalid(format!("Expected {field} to be a string.")))
}

fn bounded_string(
    value: &Value,
    field: &str,
    min: usize,
    max: usize,
) -> Result<String, BridgeError> {
    let text = as_string(value, field)?;
    let length = js_length(text);
    if length < min || length > max {
        return Err(invalid(format!(
            "{field} must be between {min} and {max} characters."
        )));
    }
    Ok(text.to_string())
}

fn trimmed_string(
    value: &Value,
    field: &str,
    min: usize,
    max: usize,
) -> Result<String, BridgeError> {
    let text = js_trim(as_string(value, field)?);
    let length = js_length(text);
    if length < min || length > max {
        return Err(invalid(format!(
            "{field} must be between {min} and {max} characters."
        )));
    }
    Ok(text.to_string())
}

/// A JavaScript number that is a finite integer, accepting `1.0` like `z.number().int()`.
fn integer(value: &Value, field: &str) -> Result<i64, BridgeError> {
    let error = || invalid(format!("Expected {field} to be an integer."));
    if let Some(number) = value.as_i64() {
        return Ok(number);
    }
    let number = value.as_f64().ok_or_else(error)?;
    if number.fract() != 0.0 || !number.is_finite() || number.abs() > 9_007_199_254_740_991.0 {
        return Err(error());
    }
    Ok(number as i64)
}

fn strict_object<'a>(
    value: &'a Value,
    name: &str,
    allowed: &[&str],
) -> Result<&'a Map<String, Value>, BridgeError> {
    let object = value
        .as_object()
        .ok_or_else(|| invalid(format!("Expected {name} to be an object.")))?;
    if let Some(key) = object.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(invalid(format!("Unrecognized key in {name}: {key}")));
    }
    Ok(object)
}

fn required<'a>(object: &'a Map<String, Value>, field: &str) -> Result<&'a Value, BridgeError> {
    object
        .get(field)
        .ok_or_else(|| invalid(format!("{field} is required.")))
}

fn is_external_url(value: &str) -> bool {
    url::Url::parse(value)
        .map(|url| matches!(url.scheme(), "https" | "mailto"))
        .unwrap_or(false)
}

/// `routePathSchema`: an in-app path whose first segment is an allowed root.
pub fn is_route_path(value: &str) -> bool {
    if !value.starts_with('/') || value.starts_with("//") || js_length(value) > 2048 {
        return false;
    }
    let raw_path = value.split(['?', '#']).next().unwrap_or_default();
    let Some(decoded) = decode_uri_component(raw_path) else {
        return false;
    };
    let segments: Vec<&str> = decoded
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    if segments
        .iter()
        .any(|segment| *segment == "." || *segment == "..")
    {
        return false;
    }
    segments
        .first()
        .is_none_or(|root| ALLOWED_ROUTE_ROOTS.contains(root))
}

pub fn route_path(value: &Value) -> Result<String, BridgeError> {
    let path = as_string(value, "path")?;
    if !is_route_path(path) {
        return Err(invalid("Expected a canonical Forge route"));
    }
    Ok(path.to_string())
}

pub fn external_url(value: &Value) -> Result<String, BridgeError> {
    let url = bounded_string(value, "url", 0, 2048)?;
    if !is_external_url(&url) {
        return Err(invalid("Expected a safe external URL"));
    }
    Ok(url)
}

pub fn unread_count(value: &Value) -> Result<i64, BridgeError> {
    let count = integer(value, "count")?;
    if !(0..=9999).contains(&count) {
        return Err(invalid("Unread count must be between 0 and 9999."));
    }
    Ok(count)
}

pub fn clipboard_text(value: &Value) -> Result<String, BridgeError> {
    bounded_string(value, "text", 0, 1_000_000)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeSource {
    System,
    Light,
    Dark,
}

pub fn theme_source(value: &Value) -> Result<ThemeSource, BridgeError> {
    match value.as_str() {
        Some("system") => Ok(ThemeSource::System),
        Some("light") => Ok(ThemeSource::Light),
        Some("dark") => Ok(ThemeSource::Dark),
        _ => Err(invalid("Expected system, light or dark.")),
    }
}

pub fn local_runtime_id(value: &Value) -> Result<&'static str, BridgeError> {
    match value.as_str() {
        Some("codex") => Ok("codex"),
        _ => Err(invalid("Unsupported local runtime.")),
    }
}

pub fn run_id(value: &Value) -> Result<String, BridgeError> {
    uuid(value, "runId")
}

fn uuid(value: &Value, field: &str) -> Result<String, BridgeError> {
    let text = as_string(value, field)?;
    if !is_uuid(text) {
        return Err(invalid(format!("Expected {field} to be a UUID.")));
    }
    Ok(text.to_string())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notification {
    pub id: String,
    pub title: String,
    pub body: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

pub fn notification(value: &Value) -> Result<Notification, BridgeError> {
    let object = strict_object(value, "notification", &["id", "title", "body", "path"])?;
    Ok(Notification {
        id: bounded_string(required(object, "id")?, "id", 1, 200)?,
        title: bounded_string(required(object, "title")?, "title", 1, 160)?,
        body: bounded_string(required(object, "body")?, "body", 1, 2000)?,
        path: object.get("path").map(route_path).transpose()?,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BeginAuth {
    pub return_to: Option<String>,
}

pub fn begin_auth(value: &Value) -> Result<BeginAuth, BridgeError> {
    let object = strict_object(value, "authentication request", &["returnTo"])?;
    Ok(BeginAuth {
        return_to: object.get("returnTo").map(route_path).transpose()?,
    })
}

pub fn complete_auth(value: &Value) -> Result<String, BridgeError> {
    let object = strict_object(value, "authentication code", &["token"])?;
    bounded_string(required(object, "token")?, "token", 1, 2048)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalRuntimeAttachment {
    pub id: String,
    pub name: String,
    pub content_type: String,
    pub size_bytes: u64,
    pub content_base64: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartLocalRuntimeRun {
    pub runtime_id: &'static str,
    pub run_id: String,
    pub runtime_session_id: Option<String>,
    pub model_id: String,
    pub reasoning_effort: String,
    pub message: String,
    pub attachments: Vec<LocalRuntimeAttachment>,
}

const REASONING_EFFORTS: &[&str] = &["none", "minimal", "low", "medium", "high", "xhigh", "max"];

fn attachment(value: &Value) -> Result<LocalRuntimeAttachment, BridgeError> {
    let object = strict_object(
        value,
        "attachment",
        &["id", "name", "contentType", "sizeBytes", "contentBase64"],
    )?;
    let name = trimmed_string(required(object, "name")?, "name", 1, 200)?;
    if name.contains('/') || name.contains('\\') || name.chars().any(|c| (c as u32) <= 31) {
        return Err(invalid("Attachment names must be plain file names."));
    }
    let size = integer(required(object, "sizeBytes")?, "sizeBytes")?;
    if size <= 0 || size as u64 > MAX_ATTACHMENT_BYTES {
        return Err(invalid("Attachment size is outside the allowed range."));
    }
    let content = bounded_string(
        required(object, "contentBase64")?,
        "contentBase64",
        1,
        7_000_000,
    )?;
    if !BASE64.is_match(&content) {
        return Err(invalid("Attachment content must be base64."));
    }
    Ok(LocalRuntimeAttachment {
        id: uuid(required(object, "id")?, "id")?,
        name,
        content_type: trimmed_string(required(object, "contentType")?, "contentType", 1, 255)?,
        size_bytes: size as u64,
        content_base64: content,
    })
}

pub fn start_local_runtime_run(value: &Value) -> Result<StartLocalRuntimeRun, BridgeError> {
    let object = strict_object(
        value,
        "local runtime run",
        &[
            "runtimeId",
            "runId",
            "runtimeSessionId",
            "modelId",
            "reasoningEffort",
            "message",
            "attachments",
        ],
    )?;
    let runtime_session_id = match required(object, "runtimeSessionId")? {
        Value::Null => None,
        value => Some(trimmed_string(value, "runtimeSessionId", 1, 255)?),
    };
    let reasoning_effort = as_string(required(object, "reasoningEffort")?, "reasoningEffort")?;
    if !REASONING_EFFORTS.contains(&reasoning_effort) {
        return Err(invalid("Unsupported reasoning effort."));
    }
    let attachments = required(object, "attachments")?
        .as_array()
        .ok_or_else(|| invalid("Expected attachments to be an array."))?;
    if attachments.len() > 20 {
        return Err(invalid(
            "A local runtime turn accepts at most 20 attachments.",
        ));
    }
    let attachments = attachments
        .iter()
        .map(attachment)
        .collect::<Result<Vec<_>, _>>()?;
    let total: u64 = attachments
        .iter()
        .map(|attachment| attachment.size_bytes)
        .sum();
    if total > MAX_TURN_ATTACHMENT_BYTES {
        return Err(invalid(
            "Local runtime attachments exceed the per-turn size limit.",
        ));
    }
    Ok(StartLocalRuntimeRun {
        runtime_id: local_runtime_id(required(object, "runtimeId")?)?,
        run_id: run_id(required(object, "runId")?)?,
        runtime_session_id,
        model_id: trimmed_string(required(object, "modelId")?, "modelId", 1, 255)?,
        reasoning_effort: reasoning_effort.to_string(),
        message: trimmed_string(required(object, "message")?, "message", 1, 100_000)?,
        attachments,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveLocalRuntimeApproval {
    pub run_id: String,
    pub approval_id: String,
    pub decision: String,
}

pub fn resolve_local_runtime_approval(
    value: &Value,
) -> Result<ResolveLocalRuntimeApproval, BridgeError> {
    let object = strict_object(
        value,
        "approval resolution",
        &["runId", "approvalId", "decision"],
    )?;
    let decision = as_string(required(object, "decision")?, "decision")?;
    if !matches!(decision, "approved" | "denied") {
        return Err(invalid("Expected approved or denied."));
    }
    Ok(ResolveLocalRuntimeApproval {
        run_id: run_id(required(object, "runId")?)?,
        approval_id: uuid(required(object, "approvalId")?, "approvalId")?,
        decision: decision.to_string(),
    })
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveLocalRuntimeToolCall {
    pub run_id: String,
    pub request_id: String,
    pub success: bool,
    /// `None` when the renderer omitted it (`undefined`), which the broker
    /// forwards differently from an explicit `null`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<Value>,
}

pub fn resolve_local_runtime_tool_call(
    value: &Value,
) -> Result<ResolveLocalRuntimeToolCall, BridgeError> {
    let object = strict_object(
        value,
        "tool-call resolution",
        &["runId", "requestId", "success", "output"],
    )?;
    let success = required(object, "success")?
        .as_bool()
        .ok_or_else(|| invalid("Expected success to be a boolean."))?;
    // `z.unknown()` accepts an omitted output; JSON.stringify then measures "undefined".
    let output = object.get("output").cloned();
    let encoded = match &output {
        Some(output) => serde_json::to_vec(output)
            .map_err(|_| invalid("Tool output is not serializable."))?
            .len(),
        None => "undefined".len(),
    };
    if encoded > MAX_TOOL_OUTPUT_BYTES {
        return Err(invalid("Local tool output exceeds the IPC size limit."));
    }
    Ok(ResolveLocalRuntimeToolCall {
        run_id: run_id(required(object, "runId")?)?,
        request_id: uuid(required(object, "requestId")?, "requestId")?,
        success,
        output,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const RUN: &str = "00000000-0000-4000-8000-000000000010";
    const OTHER: &str = "00000000-0000-4000-8000-000000000099";

    #[test]
    fn bounds_clipboard_text() {
        assert_eq!(
            clipboard_text(&json!("invite-link")).unwrap(),
            "invite-link"
        );
        assert!(clipboard_text(&json!("x".repeat(1_000_001))).is_err());
        // UTF-16 length, as zod measures it: one astral character counts twice.
        assert!(clipboard_text(&json!("😀".repeat(500_001))).is_err());
        assert!(clipboard_text(&json!(1)).is_err());
    }

    #[test]
    fn accepts_bounded_unread_counts() {
        assert_eq!(unread_count(&json!(0)).unwrap(), 0);
        assert_eq!(unread_count(&json!(42)).unwrap(), 42);
        assert_eq!(unread_count(&json!(42.0)).unwrap(), 42);
        assert!(unread_count(&json!(-1)).is_err());
        assert!(unread_count(&json!(1.5)).is_err());
        assert!(unread_count(&json!(10_000)).is_err());
        assert!(unread_count(&json!("3")).is_err());
    }

    #[test]
    fn accepts_only_supported_theme_sources() {
        assert_eq!(theme_source(&json!("system")).unwrap(), ThemeSource::System);
        assert_eq!(theme_source(&json!("light")).unwrap(), ThemeSource::Light);
        assert_eq!(theme_source(&json!("dark")).unwrap(), ThemeSource::Dark);
        assert!(theme_source(&json!("midnight")).is_err());
    }

    #[test]
    fn accepts_safe_external_urls_and_rejects_executable_protocols() {
        assert_eq!(
            external_url(&json!("https://linear.app")).unwrap(),
            "https://linear.app"
        );
        assert_eq!(
            external_url(&json!("mailto:hello@forge.com")).unwrap(),
            "mailto:hello@forge.com"
        );
        assert!(external_url(&json!("javascript:alert(1)")).is_err());
        assert!(external_url(&json!("file:///etc/passwd")).is_err());
        assert!(external_url(&json!("http://linear.app")).is_err());
        assert!(external_url(&json!(format!("https://a.test/{}", "x".repeat(2048)))).is_err());
    }

    #[test]
    fn accepts_canonical_paths_and_rejects_traversal_or_external_paths() {
        assert_eq!(
            route_path(&json!("/workspace/projects?view=active")).unwrap(),
            "/workspace/projects?view=active"
        );
        assert_eq!(route_path(&json!("/settings")).unwrap(), "/settings");
        assert_eq!(route_path(&json!("/")).unwrap(), "/");
        assert!(route_path(&json!("https://evil.test")).is_err());
        assert!(route_path(&json!("//evil.test/path")).is_err());
        assert!(route_path(&json!("/workspace/../login")).is_err());
        assert!(route_path(&json!("/workspace/%2e%2e/login")).is_err());
        assert!(route_path(&json!("/unknown")).is_err());
        assert!(route_path(&json!("/workspace/%zz")).is_err());
        assert!(route_path(&json!("/workspace/%C0")).is_err());
    }

    #[test]
    fn accepts_only_safe_authentication_return_routes() {
        assert_eq!(
            begin_auth(&json!({ "returnTo": "/inbox?view=assigned" })).unwrap(),
            BeginAuth {
                return_to: Some("/inbox?view=assigned".into())
            }
        );
        assert_eq!(
            begin_auth(&json!({})).unwrap(),
            BeginAuth { return_to: None }
        );
        assert!(begin_auth(&json!({ "returnTo": "https://evil.test" })).is_err());
        assert!(begin_auth(&json!({ "returnTo": "/workspace/../login" })).is_err());
        assert!(begin_auth(&json!({ "returnTo": "/inbox", "extra": true })).is_err());
    }

    #[test]
    fn accepts_bounded_manual_authentication_codes() {
        assert_eq!(
            complete_auth(&json!({ "token": "connection-code" })).unwrap(),
            "connection-code"
        );
        assert!(complete_auth(&json!({ "token": "" })).is_err());
        assert!(complete_auth(&json!({ "token": "x".repeat(2049) })).is_err());
        assert!(complete_auth(&json!({})).is_err());
    }

    #[test]
    fn requires_bounded_notification_content_and_an_optional_safe_route() {
        let input = json!({
            "id": "notification-1",
            "title": "Assigned to you",
            "body": "FOR-123 needs your attention",
            "path": "/inbox",
        });
        assert_eq!(
            notification(&input).unwrap(),
            Notification {
                id: "notification-1".into(),
                title: "Assigned to you".into(),
                body: "FOR-123 needs your attention".into(),
                path: Some("/inbox".into()),
            }
        );
        let mut external = input.clone();
        external["path"] = json!("https://evil.test");
        assert!(notification(&external).is_err());
        let mut long_title = input.clone();
        long_title["title"] = json!("x".repeat(161));
        assert!(notification(&long_title).is_err());
        let mut extra = input;
        extra["icon"] = json!("x");
        assert!(notification(&extra).is_err());
    }

    fn run_input() -> Value {
        json!({
            "runtimeId": "codex",
            "runId": RUN,
            "runtimeSessionId": null,
            "modelId": "gpt-codex",
            "reasoningEffort": "high",
            "message": "Summarize this workspace",
            "attachments": [],
        })
    }

    #[test]
    fn validates_local_runtime_starts_without_accepting_filesystem_paths() {
        let parsed = start_local_runtime_run(&run_input()).unwrap();
        assert_eq!(parsed.run_id, RUN);
        assert_eq!(parsed.runtime_session_id, None);
        let mut with_cwd = run_input();
        with_cwd["cwd"] = json!("/private");
        assert!(start_local_runtime_run(&with_cwd).is_err());
        let mut trimmed = run_input();
        trimmed["message"] = json!("\u{FEFF}  hello \n");
        assert_eq!(start_local_runtime_run(&trimmed).unwrap().message, "hello");
        let mut blank = run_input();
        blank["message"] = json!(" \u{3000} ");
        assert!(start_local_runtime_run(&blank).is_err());
    }

    #[test]
    fn bounds_local_runtime_attachments() {
        let attachment = |name: &str, size: u64| {
            json!({
                "id": OTHER,
                "name": name,
                "contentType": "text/plain",
                "sizeBytes": size,
                "contentBase64": "aGVsbG8=",
            })
        };
        let mut input = run_input();
        input["attachments"] = json!([attachment("notes.txt", 5)]);
        assert_eq!(
            start_local_runtime_run(&input).unwrap().attachments.len(),
            1
        );
        input["attachments"] = json!([attachment("../notes.txt", 5)]);
        assert!(start_local_runtime_run(&input).is_err());
        input["attachments"] = json!([attachment("notes\u{0007}.txt", 5)]);
        assert!(start_local_runtime_run(&input).is_err());
        input["attachments"] = json!([attachment("a.txt", 5 * 1024 * 1024 + 1)]);
        assert!(start_local_runtime_run(&input).is_err());
        input["attachments"] = json!(vec![attachment("a.txt", 5 * 1024 * 1024); 5]);
        assert!(start_local_runtime_run(&input).is_err());
        input["attachments"] = json!(vec![attachment("a.txt", 1); 21]);
        assert!(start_local_runtime_run(&input).is_err());
        let mut bad_base64 = attachment("a.txt", 1);
        bad_base64["contentBase64"] = json!("not base64!");
        input["attachments"] = json!([bad_base64]);
        assert!(start_local_runtime_run(&input).is_err());
    }

    #[test]
    fn requires_run_bound_uuid_approval_resolution() {
        let parsed = resolve_local_runtime_approval(&json!({
            "runId": RUN,
            "approvalId": OTHER,
            "decision": "denied",
        }))
        .unwrap();
        assert_eq!(parsed.decision, "denied");
        assert!(
            resolve_local_runtime_approval(&json!({
                "runId": "not-a-run",
                "approvalId": "not-an-approval",
                "decision": "approved",
            }))
            .is_err()
        );
    }

    #[test]
    fn bounds_local_runtime_tool_call_results() {
        let parsed = resolve_local_runtime_tool_call(&json!({
            "runId": RUN,
            "requestId": OTHER,
            "success": true,
            "output": { "items": [] },
        }))
        .unwrap();
        assert!(parsed.success);
        assert!(
            resolve_local_runtime_tool_call(&json!({
                "runId": RUN,
                "requestId": OTHER,
                "success": true,
                "output": "x".repeat(128 * 1024),
            }))
            .is_err()
        );
    }

    #[test]
    fn matches_zod_uuid_rules() {
        assert!(is_uuid(RUN));
        assert!(is_uuid("00000000-0000-0000-0000-000000000000"));
        assert!(is_uuid("FFFFFFFF-FFFF-4FFF-BFFF-FFFFFFFFFFFF"));
        // zod 4 requires an RFC version nibble and variant.
        assert!(!is_uuid("00000000-0000-0000-8000-000000000010"));
        assert!(!is_uuid("00000000-0000-4000-0000-000000000010"));
        assert!(!is_uuid("00000000000040008000000000000010"));
    }
}
