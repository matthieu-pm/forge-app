//! Delivers the standalone React SPA build (`bun run build:spa`) from the Rust
//! origin, so the UI and `/api` share one origin without a proxy. Page paths
//! fall back to `index.html` for client-side routing; `/api` never does.
use crate::state::AppState;
use axum::{
    body::Body,
    extract::State,
    http::{HeaderValue, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use std::path::{Component, Path, PathBuf};

pub struct Assets {
    root: PathBuf,
    index: Vec<u8>,
}

impl Assets {
    /// Loads the build directory; it must contain `index.html`.
    pub fn new(directory: impl AsRef<Path>) -> Result<Self, &'static str> {
        const INVALID: &str = "FORGE_SPA_DIR must name an SPA build directory with index.html.";
        let root = std::fs::canonicalize(directory).map_err(|_| INVALID)?;
        let index = std::fs::read(root.join("index.html")).map_err(|_| INVALID)?;
        Ok(Self { root, index })
    }

    /// `FORGE_SPA_DIR`, when set.
    pub fn from_environment() -> Result<Option<Self>, &'static str> {
        match std::env::var("FORGE_SPA_DIR") {
            Ok(directory) if !directory.is_empty() => Self::new(directory).map(Some),
            _ => Ok(None),
        }
    }

    /// The build file a request path names, if it exists inside the build.
    /// The path is percent-decoded first (build files such as
    /// `img/Logo Forge.png` have spaces), and the checks apply to the decoded
    /// form.
    fn file(&self, path: &str) -> Option<PathBuf> {
        let decoded = decode_path(path)?;
        let relative = Path::new(decoded.trim_start_matches('/'));
        if relative
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
        {
            return None;
        }
        let candidate = std::fs::canonicalize(self.root.join(relative)).ok()?;
        (candidate.starts_with(&self.root) && candidate.is_file()).then_some(candidate)
    }
}

/// Decodes each segment on its own, so an encoded `/` cannot add one. A
/// segment that decodes to a separator, a NUL, a dot segment or invalid
/// UTF-8 refuses the whole path.
fn decode_path(path: &str) -> Option<String> {
    let mut segments = Vec::new();
    for segment in path.split('/') {
        let decoded = percent_encoding::percent_decode_str(segment)
            .decode_utf8()
            .ok()?;
        if decoded.contains(['/', '\\', '\0']) || decoded == "." || decoded == ".." {
            return None;
        }
        segments.push(decoded);
    }
    Some(segments.join("/"))
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        Some("txt") => "text/plain; charset=utf-8",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}

fn respond(method: &Method, body: Vec<u8>, kind: &'static str, cache: &'static str) -> Response {
    let mut response = if method == Method::HEAD {
        Body::empty().into_response()
    } else {
        Body::from(body).into_response()
    };
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

/// Router fallback: a build file, else `index.html` for page paths.
pub(crate) async fn serve(State(state): State<AppState>, method: Method, uri: Uri) -> Response {
    let path = uri.path();
    let Some(assets) = state.spa.as_deref() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if (method != Method::GET && method != Method::HEAD)
        || path == "/api"
        || path.starts_with("/api/")
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    if let Some(file) = assets.file(path) {
        let Ok(body) = tokio::fs::read(&file).await else {
            return StatusCode::NOT_FOUND.into_response();
        };
        // Vite fingerprints everything under /assets/.
        let cache = if path.starts_with("/assets/") {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        };
        return respond(&method, body, content_type(&file), cache);
    }
    // A missing asset is a 404. Any other path is a client-side route, even
    // with dots in it (invite links carry signed tokens).
    let last = Path::new(path.rsplit('/').next().unwrap_or_default());
    if path.starts_with("/assets/") || content_type(last) != "application/octet-stream" {
        return StatusCode::NOT_FOUND.into_response();
    }
    respond(
        &method,
        assets.index.clone(),
        "text/html; charset=utf-8",
        "no-cache",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::to_bytes, http::Request};
    use tower::ServiceExt;

    fn build() -> (tempfile_dir::Dir, AppState) {
        let dir = tempfile_dir::Dir::new();
        std::fs::create_dir_all(dir.0.join("assets")).unwrap();
        std::fs::write(dir.0.join("index.html"), "<div id=forge-app></div>").unwrap();
        std::fs::write(dir.0.join("assets/main-abc.js"), "console.log(1)").unwrap();
        std::fs::write(dir.0.join("favicon.png"), [137, 80]).unwrap();
        std::fs::create_dir_all(dir.0.join("img")).unwrap();
        std::fs::write(dir.0.join("img/Logo Forge.png"), "logo").unwrap();
        let state = AppState::default().with_spa(Assets::new(&dir.0).unwrap());
        (dir, state)
    }

    mod tempfile_dir {
        pub struct Dir(pub std::path::PathBuf);
        impl Dir {
            pub fn new() -> Self {
                let path = std::env::temp_dir().join(format!("forge-spa-{}", uuid::Uuid::new_v4()));
                std::fs::create_dir_all(&path).unwrap();
                Self(path)
            }
        }
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    async fn get(state: &AppState, method: Method, path: &str) -> (StatusCode, String, String) {
        let response = crate::router_with_state(state.clone())
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let cache = response
            .headers()
            .get(header::CACHE_CONTROL)
            .map(|value| value.to_str().unwrap().to_owned())
            .unwrap_or_default();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, cache, String::from_utf8_lossy(&body).into_owned())
    }

    #[tokio::test]
    async fn page_paths_fall_back_to_the_index_and_assets_are_immutable() {
        let (_dir, state) = build();
        for path in [
            "/",
            "/teams/eng/issues",
            "/settings/profile",
            "/join/eyJhbGciOiJIUzI1NiJ9.eyJ3Ijo3fQ.c2ln",
        ] {
            let (status, cache, body) = get(&state, Method::GET, path).await;
            assert_eq!(status, StatusCode::OK, "{path}");
            assert_eq!(cache, "no-cache", "{path}");
            assert!(body.contains("forge-app"), "{path}");
        }
        let (status, cache, body) = get(&state, Method::GET, "/assets/main-abc.js").await;
        assert_eq!(
            (status, cache.as_str(), body.as_str()),
            (
                StatusCode::OK,
                "public, max-age=31536000, immutable",
                "console.log(1)"
            )
        );
        let (status, _, body) = get(&state, Method::HEAD, "/favicon.png").await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, ""));
    }

    #[tokio::test]
    async fn serves_build_files_whose_names_are_percent_encoded() {
        let (_dir, state) = build();
        let (status, cache, body) = get(&state, Method::GET, "/img/Logo%20Forge.png").await;
        assert_eq!(
            (status, cache.as_str(), body.as_str()),
            (StatusCode::OK, "no-cache", "logo")
        );
        let (status, _, body) = get(&state, Method::GET, "/assets/main%2Dabc.js").await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "console.log(1)"));
    }

    #[test]
    fn decoding_refuses_encoded_separators_nuls_and_dot_segments() {
        assert_eq!(
            decode_path("/img/Logo%20Forge.png").as_deref(),
            Some("/img/Logo Forge.png")
        );
        for path in [
            "/%2e%2e/secret",
            "/assets/%2E%2E/secret",
            "/assets/%2e/main-abc.js",
            "/assets/..%2fsecret",
            "/assets/..%2Fsecret",
            "/assets/..%5csecret",
            "/img/logo%00.png",
            "/img/%ff.png",
            "/..",
        ] {
            assert_eq!(decode_path(path), None, "{path}");
        }
    }

    #[tokio::test]
    async fn api_paths_missing_assets_and_escapes_are_not_the_app() {
        let (dir, state) = build();
        for path in ["/api", "/api/unknown", "/assets/missing.js", "/missing.css"] {
            let (status, _, _) = get(&state, Method::GET, path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        }
        let secret = dir.0.with_extension("secret");
        std::fs::write(&secret, "outside").unwrap();
        let name = secret.file_name().unwrap().to_str().unwrap().to_owned();
        for path in [
            format!("/../{name}"),
            format!("/assets/..%2f{name}"),
            format!("/assets/%2e%2e/{name}"),
            format!("/%2e%2e/{name}"),
            format!("/%2E%2E/{name}"),
            format!("/img/..%5c..%5c{name}"),
            format!("/%2e%2e%2f{name}"),
        ] {
            let (_, _, body) = get(&state, Method::GET, &path).await;
            assert!(!body.contains("outside"), "{path}");
        }
        std::fs::remove_file(secret).unwrap();
        for path in [
            "/img/logo%00.png",
            "/img/%ff.png",
            "/assets/%2e%2e/main-abc.js",
        ] {
            let (status, _, _) = get(&state, Method::GET, path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        }
        let (status, _, _) = get(&state, Method::POST, "/teams/eng").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _, _) = get(&AppState::default(), Method::GET, "/teams/eng").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
}
