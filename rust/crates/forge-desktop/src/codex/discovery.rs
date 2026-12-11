//! Codex CLI discovery, ported from `model-broker/cli-discovery.ts`. Only an
//! executable in a known or absolute PATH location that no other user can
//! modify is trusted, and it runs with a minimal environment.

use std::collections::HashMap;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredCli {
    pub executable_path: PathBuf,
}

pub fn candidate_executable_paths(
    command: &str,
    environment: &HashMap<String, String>,
) -> Vec<PathBuf> {
    let mut directories: Vec<PathBuf> = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"]
        .into_iter()
        .map(PathBuf::from)
        .collect();
    if let Some(home) = environment
        .get("USERPROFILE")
        .or_else(|| environment.get("HOME"))
    {
        let home = Path::new(home);
        directories.push(home.join(".local/bin"));
        directories.push(home.join(".bun/bin"));
        directories.push(home.join(".npm-global/bin"));
    }
    directories.extend(
        environment
            .get("PATH")
            .map(String::as_str)
            .unwrap_or_default()
            .split(':')
            .map(Path::new)
            .filter(|entry| entry.is_absolute())
            .map(Path::to_path_buf),
    );
    directories
        .into_iter()
        .map(|directory| directory.join(command))
        .collect()
}

/// The resolved path when the candidate is a regular executable file that is
/// not group/world writable and is owned by root or the current user.
pub fn validate_trusted_executable(candidate: &Path) -> Option<PathBuf> {
    let resolved = std::fs::canonicalize(candidate).ok()?;
    let metadata = std::fs::metadata(&resolved).ok()?;
    if !metadata.is_file() || metadata.permissions().mode() & 0o022 != 0 {
        return None;
    }
    // SAFETY: getuid has no preconditions and cannot fail.
    let user = unsafe { libc::getuid() };
    if metadata.uid() != 0 && metadata.uid() != user {
        return None;
    }
    let path = std::ffi::CString::new(resolved.as_os_str().as_encoded_bytes()).ok()?;
    // SAFETY: `path` is a valid NUL-terminated string for the call's duration.
    (unsafe { libc::access(path.as_ptr(), libc::X_OK) } == 0).then_some(resolved)
}

pub fn process_environment() -> HashMap<String, String> {
    std::env::vars().collect()
}

pub fn discover_codex_cli() -> Option<DiscoveredCli> {
    let mut seen = std::collections::HashSet::new();
    candidate_executable_paths("codex", &process_environment())
        .into_iter()
        .filter(|candidate| seen.insert(candidate.clone()))
        .find_map(|candidate| validate_trusted_executable(&candidate))
        .map(|executable_path| DiscoveredCli { executable_path })
}

/// Only what the CLI needs; provider credentials and overrides are dropped.
pub fn sanitized_process_environment(
    executable_path: &Path,
    environment: &HashMap<String, String>,
) -> Vec<(String, String)> {
    let directory = executable_path
        .parent()
        .map(|parent| parent.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".into());
    let path = [
        directory.as_str(),
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/usr/bin",
        "/bin",
    ]
    .join(":");
    [
        ("HOME", environment.get("HOME").cloned()),
        ("USERPROFILE", environment.get("USERPROFILE").cloned()),
        (
            "LANG",
            Some(
                environment
                    .get("LANG")
                    .cloned()
                    .unwrap_or_else(|| "en_US.UTF-8".into()),
            ),
        ),
        ("LC_ALL", environment.get("LC_ALL").cloned()),
        ("PATH", Some(path)),
        ("TMPDIR", environment.get("TMPDIR").cloned()),
    ]
    .into_iter()
    .filter_map(|(name, value)| value.map(|value| (name.to_string(), value)))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn executable(mode: u32) -> (PathBuf, PathBuf) {
        let directory =
            std::env::temp_dir().join(format!("forge-cli-discovery-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&directory).unwrap();
        let file = directory.join("codex");
        std::fs::write(&file, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
        (directory, file)
    }

    #[test]
    fn accepts_an_executable_owned_by_the_current_user() {
        let (directory, file) = executable(0o700);
        let resolved = validate_trusted_executable(&file).unwrap();
        assert!(resolved.to_string_lossy().contains("forge-cli-discovery-"));
        for mode in [0o720, 0o702, 0o600] {
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
            assert_eq!(validate_trusted_executable(&file), None, "{mode:o}");
        }
        assert_eq!(validate_trusted_executable(&directory), None);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn uses_only_absolute_path_entries_as_candidates() {
        let environment = HashMap::from([
            ("HOME".to_string(), "/Users/example".to_string()),
            ("PATH".to_string(), "relative:/trusted/bin".to_string()),
        ]);
        let paths = candidate_executable_paths("codex", &environment);
        assert!(paths.contains(&PathBuf::from("/trusted/bin/codex")));
        assert!(paths.contains(&PathBuf::from("/Users/example/.bun/bin/codex")));
        assert!(!paths.contains(&PathBuf::from("relative/codex")));
        assert_eq!(paths[0], PathBuf::from("/opt/homebrew/bin/codex"));
    }

    #[test]
    fn does_not_inherit_provider_credentials_or_billing_overrides() {
        let environment = HashMap::from([
            ("HOME".to_string(), "/Users/example".to_string()),
            ("OPENAI_API_KEY".to_string(), "secret".to_string()),
            ("ANTHROPIC_API_KEY".to_string(), "secret".to_string()),
            (
                "OPENAI_BASE_URL".to_string(),
                "https://override.invalid".to_string(),
            ),
        ]);
        let sanitized = sanitized_process_environment(Path::new("/tools/bin/codex"), &environment);
        let names: Vec<&str> = sanitized.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["HOME", "LANG", "PATH"]);
        assert_eq!(
            sanitized[2].1,
            "/tools/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin"
        );
        assert_eq!(sanitized[1].1, "en_US.UTF-8");
    }
}
