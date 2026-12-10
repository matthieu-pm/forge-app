//! Navigation and deep-link policy, ported from
//! `apps/forge/electron/main/navigation-policy.ts`.

use url::Url;

use crate::contract::{ALLOWED_ROUTE_ROOTS, decode_uri_component};

pub const PRODUCT_DEEP_LINK_SCHEME: &str = "forge";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavigationDecision {
    Allow,
    OpenExternal(String),
    Deny,
}

/// Keeps the exact application origin in the window; sends safe public links to
/// the default browser and refuses everything else.
pub fn classify_navigation(target: &str, app_origin: &str) -> NavigationDecision {
    let (Ok(target), Ok(origin)) = (Url::parse(target), Url::parse(app_origin)) else {
        return NavigationDecision::Deny;
    };
    if target.origin() == origin.origin() {
        return NavigationDecision::Allow;
    }
    if matches!(target.scheme(), "https" | "mailto") {
        return NavigationDecision::OpenExternal(target.to_string());
    }
    NavigationDecision::Deny
}

/// WKWebView asks the navigation hook about every frame, unlike Electron's
/// main-frame `will-navigate`. Inert documents that inherit their parent's
/// origin must stay loadable so empty and `srcdoc` iframes keep working.
pub fn classify_webview_navigation(target: &str, app_origin: &str) -> NavigationDecision {
    if matches!(target, "about:blank" | "about:srcdoc") {
        return NavigationDecision::Allow;
    }
    classify_navigation(target, app_origin)
}

/// True when `url` belongs to the trusted application origin.
pub fn is_app_origin(url: &Url, app_origin: &str) -> bool {
    Url::parse(app_origin).is_ok_and(|origin| url.origin() == origin.origin())
}

/// Maps `forge://<root>/<path>` onto a canonical in-app route.
pub fn route_from_deep_link(deep_link: &str) -> Option<String> {
    let rest = deep_link.strip_prefix("forge://")?;
    let route_source = rest.split(['?', '#']).next().unwrap_or_default();
    let decoded = decode_uri_component(route_source)?;
    if decoded
        .split('/')
        .any(|segment| segment.is_empty() || segment == "." || segment == "..")
    {
        return None;
    }

    let url = Url::parse(deep_link).ok()?;
    let host = url.host_str()?;
    if url.scheme() != PRODUCT_DEEP_LINK_SCHEME
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || !ALLOWED_ROUTE_ROOTS.contains(&host)
    {
        return None;
    }

    let path = if url.path() == "/" { "" } else { url.path() };
    let search = url
        .query()
        .map(|query| format!("?{query}"))
        .unwrap_or_default();
    let hash = url
        .fragment()
        .map(|fragment| format!("#{fragment}"))
        .unwrap_or_default();
    Some(format!("/{host}{path}{search}{hash}"))
}

/// The first `forge://` argument, as Electron reads startup and second-instance argv.
pub fn deep_link_from_arguments<I, S>(arguments: I) -> Option<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    arguments
        .into_iter()
        .find(|argument| argument.as_ref().starts_with("forge://"))
        .map(|argument| argument.as_ref().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP_ORIGIN: &str = "https://app.forge.com";

    #[test]
    fn keeps_only_the_exact_forge_origin_inside_the_application() {
        assert_eq!(
            classify_navigation("https://app.forge.com/workspace/projects", APP_ORIGIN),
            NavigationDecision::Allow
        );
        assert_eq!(
            classify_navigation("https://app.forge.com.evil.test/steal", APP_ORIGIN),
            NavigationDecision::OpenExternal("https://app.forge.com.evil.test/steal".into())
        );
        assert_eq!(
            classify_navigation("http://app.forge.com/workspace", APP_ORIGIN),
            NavigationDecision::Deny
        );
    }

    #[test]
    fn opens_safe_public_links_outside_and_rejects_executable_schemes() {
        assert_eq!(
            classify_navigation("https://linear.app", APP_ORIGIN),
            NavigationDecision::OpenExternal("https://linear.app/".into())
        );
        assert_eq!(
            classify_navigation("mailto:hello@forge.com", APP_ORIGIN),
            NavigationDecision::OpenExternal("mailto:hello@forge.com".into())
        );
        assert_eq!(
            classify_navigation("javascript:alert(1)", APP_ORIGIN),
            NavigationDecision::Deny
        );
        assert_eq!(
            classify_navigation("file:///etc/passwd", APP_ORIGIN),
            NavigationDecision::Deny
        );
        assert_eq!(
            classify_navigation("not a url", APP_ORIGIN),
            NavigationDecision::Deny
        );
    }

    #[test]
    fn keeps_inert_and_same_origin_frames_loadable() {
        assert_eq!(
            classify_webview_navigation("about:blank", APP_ORIGIN),
            NavigationDecision::Allow
        );
        assert_eq!(
            classify_webview_navigation("about:srcdoc", APP_ORIGIN),
            NavigationDecision::Allow
        );
        assert_eq!(
            classify_webview_navigation("blob:https://app.forge.com/2f1c6c1e", APP_ORIGIN),
            NavigationDecision::Allow
        );
        assert_eq!(
            classify_webview_navigation("blob:https://evil.test/2f1c6c1e", APP_ORIGIN),
            NavigationDecision::Deny
        );
        assert_eq!(
            classify_webview_navigation("about:config", APP_ORIGIN),
            NavigationDecision::Deny
        );
        assert_eq!(
            classify_webview_navigation("data:text/html,<script>1</script>", APP_ORIGIN),
            NavigationDecision::Deny
        );
    }

    #[test]
    fn maps_forge_deep_links_onto_canonical_application_routes() {
        assert_eq!(
            route_from_deep_link("forge://inbox").as_deref(),
            Some("/inbox")
        );
        assert_eq!(
            route_from_deep_link("forge://workspace/projects?view=active#top").as_deref(),
            Some("/workspace/projects?view=active#top")
        );
    }

    #[test]
    fn rejects_malformed_unknown_and_traversal_links() {
        assert_eq!(route_from_deep_link("https://app.forge.com/inbox"), None);
        assert_eq!(route_from_deep_link("forge://unknown/path"), None);
        assert_eq!(route_from_deep_link("forge://workspace/%2e%2e/login"), None);
        assert_eq!(route_from_deep_link("forge://workspace/"), None);
        assert_eq!(route_from_deep_link("forge://user@inbox"), None);
        assert_eq!(route_from_deep_link("forge://inbox:80"), None);
        assert_eq!(route_from_deep_link("forge://inbox/%zz"), None);
    }

    #[test]
    fn finds_deep_links_in_launch_arguments() {
        assert_eq!(
            deep_link_from_arguments(["/Applications/Forge.app", "forge://inbox"]).as_deref(),
            Some("forge://inbox")
        );
        assert_eq!(deep_link_from_arguments(["--flag"]), None);
    }

    #[test]
    fn recognises_the_trusted_origin_only() {
        assert!(is_app_origin(
            &Url::parse("https://app.forge.com/inbox").unwrap(),
            APP_ORIGIN
        ));
        assert!(!is_app_origin(
            &Url::parse("https://evil.test/").unwrap(),
            APP_ORIGIN
        ));
        assert!(!is_app_origin(
            &Url::parse("https://app.forge.com:8443/").unwrap(),
            APP_ORIGIN
        ));
    }
}
