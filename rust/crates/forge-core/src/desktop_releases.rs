//! Desktop release registration contract, ported from the source's
//! `desktop-release-contract.ts`, plus the Tauri updater bundle extension.
use base64::Engine;
use serde_json::{Map, Value};

pub const VERSION_MESSAGE: &str = "Use a semantic version without a v prefix.";
pub const INVALID_MESSAGE: &str = "The desktop release request is invalid.";
pub const MAX_ARTIFACTS: usize = 6;
pub const MAX_SIGNATURE_LENGTH: usize = 4096;
/// Electron (Squirrel.Mac) needs the zip; the public download page uses the dmg.
pub const REQUIRED_ARTIFACTS: [&str; 4] = ["arm64:dmg", "arm64:zip", "x64:dmg", "x64:zip"];
pub const UPDATER_ARTIFACTS: [&str; 2] = ["arm64:tar.gz", "x64:tar.gz"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Architecture {
    Arm64,
    X64,
}

impl Architecture {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Arm64 => "arm64",
            Self::X64 => "x64",
        }
    }
    /// Electron's `process.arch` spelling used by the Squirrel feed path.
    pub fn from_electron(value: &str) -> Option<Self> {
        match value {
            "arm64" => Some(Self::Arm64),
            "x64" => Some(Self::X64),
            _ => None,
        }
    }
    /// Tauri's `{{arch}}` updater endpoint variable.
    pub fn from_tauri(value: &str) -> Option<Self> {
        match value {
            "aarch64" => Some(Self::Arm64),
            "x86_64" => Some(Self::X64),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dmg,
    Zip,
    /// Tauri updater bundle: a gzip tarball of `Forge.app`, minisign-signed.
    TarGz,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dmg => "dmg",
            Self::Zip => "zip",
            Self::TarGz => "tar.gz",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Artifact {
    pub architecture: Architecture,
    pub kind: Kind,
    pub object_key: String,
    pub sha256: String,
    pub size_bytes: i64,
    pub notarization_ref: Option<String>,
    pub signature: Option<String>,
}

impl Artifact {
    pub fn identity(&self) -> String {
        format!("{}:{}", self.architecture.as_str(), self.kind.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registration {
    pub version: String,
    pub release_notes: String,
    pub artifacts: Vec<Artifact>,
}

/// `^\d+\.\d+\.\d+$` with ASCII digits, like the source's Zod regex.
pub fn is_version(value: &str) -> bool {
    let parts: Vec<&str> = value.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

pub fn parse_version(value: &str) -> Result<&str, &'static str> {
    if is_version(value) {
        Ok(value)
    } else {
        Err(VERSION_MESSAGE)
    }
}

fn object_key_matches(key: &str) -> bool {
    let Some(rest) = key.strip_prefix("desktop/v") else {
        return false;
    };
    let Some((version, rest)) = rest.split_once('/') else {
        return false;
    };
    let Some(rest) = rest.strip_prefix("darwin/") else {
        return false;
    };
    let Some((architecture, file)) = rest.split_once('/') else {
        return false;
    };
    is_version(version)
        && Architecture::from_electron(architecture).is_some()
        && !file.is_empty()
        && file
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'/' | b'-'))
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The contents of a Tauri `.sig` file: base64 of a minisign signature text.
pub fn is_updater_signature(value: &str) -> bool {
    if value.is_empty() || value.len() > MAX_SIGNATURE_LENGTH {
        return false;
    }
    let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(value) else {
        return false;
    };
    let Ok(text) = std::str::from_utf8(&decoded) else {
        return false;
    };
    let lines: Vec<&str> = text.lines().collect();
    lines.len() >= 4
        && lines[0].starts_with("untrusted comment:")
        && lines[2].starts_with("trusted comment:")
        && [lines[1], lines[3]].iter().all(|line| {
            !line.is_empty()
                && base64::engine::general_purpose::STANDARD
                    .decode(line)
                    .is_ok()
        })
}

fn string<'a>(object: &'a Map<String, Value>, key: &str) -> Result<&'a str, &'static str> {
    object
        .get(key)
        .and_then(Value::as_str)
        .ok_or(INVALID_MESSAGE)
}

fn positive_safe_integer(value: &Value) -> Option<i64> {
    const MAX_SAFE: i64 = (1 << 53) - 1;
    let integer = if let Some(v) = value.as_i64() {
        v
    } else {
        let v = value.as_f64()?;
        if v.fract() != 0.0 || !(1.0..=MAX_SAFE as f64).contains(&v) {
            return None;
        }
        v as i64
    };
    (1..=MAX_SAFE).contains(&integer).then_some(integer)
}

fn artifact(value: &Value) -> Result<Artifact, &'static str> {
    let object = value.as_object().ok_or(INVALID_MESSAGE)?;
    const KEYS: [&str; 8] = [
        "platform",
        "architecture",
        "kind",
        "objectKey",
        "sha256",
        "sizeBytes",
        "notarizationRef",
        "signature",
    ];
    if object.keys().any(|key| !KEYS.contains(&key.as_str())) {
        return Err(INVALID_MESSAGE);
    }
    if string(object, "platform")? != "darwin" {
        return Err(INVALID_MESSAGE);
    }
    let architecture =
        Architecture::from_electron(string(object, "architecture")?).ok_or(INVALID_MESSAGE)?;
    let kind = match string(object, "kind")? {
        "dmg" => Kind::Dmg,
        "zip" => Kind::Zip,
        "tar.gz" => Kind::TarGz,
        _ => return Err(INVALID_MESSAGE),
    };
    let object_key = string(object, "objectKey")?;
    let sha256 = string(object, "sha256")?;
    if !object_key_matches(object_key) || !is_sha256(sha256) {
        return Err(INVALID_MESSAGE);
    }
    let size_bytes = object
        .get("sizeBytes")
        .and_then(positive_safe_integer)
        .ok_or(INVALID_MESSAGE)?;
    let notarization_ref = match object.get("notarizationRef") {
        None => None,
        Some(Value::String(v)) if (1..=500).contains(&crate::text::length(v)) => Some(v.clone()),
        Some(_) => return Err(INVALID_MESSAGE),
    };
    let signature = match (kind, object.get("signature")) {
        (Kind::TarGz, Some(Value::String(v))) if is_updater_signature(v) => Some(v.clone()),
        (Kind::Dmg | Kind::Zip, None) => None,
        _ => return Err(INVALID_MESSAGE),
    };
    Ok(Artifact {
        architecture,
        kind,
        object_key: object_key.into(),
        sha256: sha256.into(),
        size_bytes,
        notarization_ref,
        signature,
    })
}

/// Strict registration body. The source accepts at most four artifacts; the
/// Tauri updater bundles add one per architecture.
pub fn parse_registration(value: &Value) -> Result<Registration, &'static str> {
    let object = value.as_object().ok_or(INVALID_MESSAGE)?;
    if object
        .keys()
        .any(|key| !["version", "releaseNotes", "artifacts"].contains(&key.as_str()))
    {
        return Err(INVALID_MESSAGE);
    }
    let version = parse_version(string(object, "version")?)?.to_owned();
    let release_notes = match object.get("releaseNotes") {
        None => String::new(),
        Some(Value::String(v)) if crate::text::length(v) <= 20_000 => v.clone(),
        Some(_) => return Err(INVALID_MESSAGE),
    };
    let artifacts = object
        .get("artifacts")
        .and_then(Value::as_array)
        .filter(|a| (1..=MAX_ARTIFACTS).contains(&a.len()))
        .ok_or(INVALID_MESSAGE)?
        .iter()
        .map(artifact)
        .collect::<Result<_, _>>()?;
    Ok(Registration {
        version,
        release_notes,
        artifacts,
    })
}

/// The first identity a promotion still lacks. Electron-era releases need
/// the four source artifacts. Once a release carries any updater bundle it
/// needs one for each architecture, so no Tauri client is left without one.
pub fn missing_identity(identities: &[String]) -> Option<&'static str> {
    let has = |required: &str| identities.iter().any(|i| i == required);
    REQUIRED_ARTIFACTS
        .into_iter()
        .find(|required| !has(required))
        .or_else(|| {
            if UPDATER_ARTIFACTS.into_iter().any(has) {
                UPDATER_ARTIFACTS
                    .into_iter()
                    .find(|required| !has(required))
            } else {
                None
            }
        })
}

/// The public URL the source derives with `new URL("/" + key, origin)`.
pub fn public_artifact_url(origin: Option<&str>, object_key: &str) -> Result<String, &'static str> {
    let configured = origin
        .map(crate::text::trim)
        .filter(|v| !v.is_empty())
        .ok_or("FORGE_DESKTOP_DOWNLOAD_ORIGIN is not configured.")?;
    const UNSAFE: &str = "FORGE_DESKTOP_DOWNLOAD_ORIGIN must be a safe HTTPS URL.";
    // The source's `new URL` throws its own TypeError message.
    let origin = url::Url::parse(configured).map_err(|_| "Invalid URL")?;
    if origin.scheme() != "https"
        || !origin.username().is_empty()
        || origin.password().is_some()
        || origin.query().is_some_and(|q| !q.is_empty())
        || origin.fragment().is_some_and(|f| !f.is_empty())
    {
        return Err(UNSAFE);
    }
    origin
        .join(&format!("/{object_key}"))
        .map(String::from)
        .map_err(|_| UNSAFE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn signature() -> String {
        let text = "untrusted comment: signature from tauri secret key\nRUQfixture01234567890A==\ntrusted comment: timestamp:1796947200\tfile:Forge.app.tar.gz\nZml4dHVyZQ==\n";
        base64::engine::general_purpose::STANDARD.encode(text)
    }

    fn body(artifacts: Value) -> Value {
        json!({"version":"1.2.3","releaseNotes":"","artifacts":artifacts})
    }

    fn valid(kind: &str, architecture: &str) -> Value {
        let extension = if kind == "tar.gz" { "app.tar.gz" } else { kind };
        let mut artifact = json!({
            "platform":"darwin",
            "architecture":architecture,
            "kind":kind,
            "objectKey":format!("desktop/v1.2.3/darwin/{architecture}/Forge-1.2.3-{architecture}.{extension}"),
            "sha256":"a".repeat(64),
            "sizeBytes":42,
        });
        if kind == "tar.gz" {
            artifact["signature"] = signature().into();
        }
        artifact
    }

    #[test]
    fn rejects_malformed_or_mutable_artifact_metadata() {
        let parsed = parse_registration(&json!({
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
        }));
        assert_eq!(parsed, Err(INVALID_MESSAGE));
    }

    #[test]
    fn accepts_the_source_shape_and_defaults_release_notes() {
        let mut zip = valid("zip", "x64");
        zip["notarizationRef"] = "https://ci.example/job/1".into();
        zip["sizeBytes"] = json!(42.0);
        let parsed =
            parse_registration(&json!({"version":"1.2.3","artifacts":[valid("dmg","arm64"),zip]}))
                .unwrap();
        assert_eq!(parsed.release_notes, "");
        assert_eq!(parsed.artifacts[1].size_bytes, 42);
        assert_eq!(
            parsed.artifacts[1].notarization_ref.as_deref(),
            Some("https://ci.example/job/1")
        );
    }

    #[test]
    fn enforces_strict_fields_and_bounds() {
        for version in ["v1.2.3", "1.2", "1.2.3\n", "1.2.3.4", "1.a.3"] {
            assert_eq!(
                parse_registration(&json!({"version":version,"artifacts":[valid("dmg","arm64")]})),
                Err(VERSION_MESSAGE),
                "{version}"
            );
        }
        let cases = [
            json!({"version":1,"artifacts":[valid("dmg","arm64")]}),
            json!({"version":"1.2.3","artifacts":[]}),
            json!({"version":"1.2.3","artifacts":[valid("dmg","arm64")],"extra":true}),
            json!({"version":"1.2.3","releaseNotes":null,"artifacts":[valid("dmg","arm64")]}),
            json!({"version":"1.2.3","releaseNotes":"x".repeat(20_001),"artifacts":[valid("dmg","arm64")]}),
            body(json!(vec![valid("dmg", "arm64"); 7])),
        ];
        for case in cases {
            assert_eq!(parse_registration(&case), Err(INVALID_MESSAGE), "{case}");
        }
        assert!(
            parse_registration(&json!({"version":"1.2.3","releaseNotes":"é".repeat(20_000),"artifacts":[valid("dmg","arm64")]})).is_ok()
        );
        let mutate = |key: &str, value: Value| {
            let mut artifact = valid("zip", "arm64");
            if value.is_null() {
                artifact.as_object_mut().unwrap().remove(key);
            } else {
                artifact[key] = value;
            }
            parse_registration(&body(json!([artifact])))
        };
        for (key, value) in [
            ("platform", json!("linux")),
            ("architecture", json!("universal")),
            ("kind", json!("pkg")),
            ("objectKey", json!("desktop/v1.2.3/darwin/arm64/")),
            ("objectKey", json!("desktop/v1.2.3/linux/arm64/Forge.zip")),
            ("objectKey", json!("desktop/v1.2.3/darwin/arm64/Forge zip")),
            ("sha256", json!("A".repeat(64))),
            ("sizeBytes", json!(0)),
            ("sizeBytes", json!(1.5)),
            ("sizeBytes", json!(9_007_199_254_740_992_i64)),
            ("sizeBytes", json!("42")),
            ("notarizationRef", json!("")),
            ("notarizationRef", json!("x".repeat(501))),
            ("signature", json!(signature())),
            ("unexpected", json!(1)),
            ("sha256", Value::Null),
        ] {
            assert_eq!(
                mutate(key, value.clone()),
                Err(INVALID_MESSAGE),
                "{key} {value}"
            );
        }
    }

    #[test]
    fn updater_bundles_require_a_minisign_signature() {
        let parsed = parse_registration(&body(json!([valid("tar.gz", "arm64")]))).unwrap();
        assert_eq!(parsed.artifacts[0].kind, Kind::TarGz);
        assert_eq!(parsed.artifacts[0].signature, Some(signature()));
        for value in [
            Value::Null,
            json!(""),
            json!("not base64!"),
            json!(base64::engine::general_purpose::STANDARD.encode("plain text")),
            json!("A".repeat(MAX_SIGNATURE_LENGTH + 4)),
        ] {
            let mut artifact = valid("tar.gz", "arm64");
            if value.is_null() {
                artifact.as_object_mut().unwrap().remove("signature");
            } else {
                artifact["signature"] = value;
            }
            assert_eq!(
                parse_registration(&body(json!([artifact]))),
                Err(INVALID_MESSAGE)
            );
        }
        assert!(
            parse_registration(&body(json!(vec![
                valid("dmg", "arm64"),
                valid("zip", "arm64"),
                valid("tar.gz", "arm64"),
                valid("dmg", "x64"),
                valid("zip", "x64"),
                valid("tar.gz", "x64"),
            ])))
            .is_ok()
        );
    }

    #[test]
    fn promotion_requires_the_source_set_and_both_updater_bundles_together() {
        let ids = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(missing_identity(&ids(&[])), Some("arm64:dmg"));
        assert_eq!(
            missing_identity(&ids(&["arm64:dmg", "arm64:zip", "x64:zip"])),
            Some("x64:dmg")
        );
        assert_eq!(missing_identity(&ids(&REQUIRED_ARTIFACTS)), None);
        let mut tauri = ids(&REQUIRED_ARTIFACTS);
        tauri.push("x64:tar.gz".into());
        assert_eq!(missing_identity(&tauri), Some("arm64:tar.gz"));
        tauri.push("arm64:tar.gz".into());
        assert_eq!(missing_identity(&tauri), None);
    }

    #[test]
    fn public_urls_follow_the_source_origin_rules() {
        let key = "desktop/v1.2.3/darwin/arm64/Forge.zip";
        assert_eq!(
            public_artifact_url(Some(" https://downloads.example.com/base/ "), key).unwrap(),
            "https://downloads.example.com/desktop/v1.2.3/darwin/arm64/Forge.zip"
        );
        assert_eq!(
            public_artifact_url(None, key),
            Err("FORGE_DESKTOP_DOWNLOAD_ORIGIN is not configured.")
        );
        assert_eq!(
            public_artifact_url(Some("   "), key),
            Err("FORGE_DESKTOP_DOWNLOAD_ORIGIN is not configured.")
        );
        for unsafe_origin in [
            "http://downloads.example.com",
            "https://user:pass@downloads.example.com",
            "https://downloads.example.com/?token=1",
            "https://downloads.example.com/#x",
        ] {
            assert_eq!(
                public_artifact_url(Some(unsafe_origin), key),
                Err("FORGE_DESKTOP_DOWNLOAD_ORIGIN must be a safe HTTPS URL."),
                "{unsafe_origin}"
            );
        }
        assert_eq!(
            public_artifact_url(Some("not a url"), key),
            Err("Invalid URL")
        );
    }

    #[test]
    fn architectures_map_from_electron_and_tauri_spellings() {
        assert_eq!(
            Architecture::from_electron("arm64"),
            Some(Architecture::Arm64)
        );
        assert_eq!(Architecture::from_electron("aarch64"), None);
        assert_eq!(
            Architecture::from_tauri("aarch64"),
            Some(Architecture::Arm64)
        );
        assert_eq!(Architecture::from_tauri("x86_64"), Some(Architecture::X64));
        assert_eq!(Architecture::from_tauri("x64"), None);
    }
}
