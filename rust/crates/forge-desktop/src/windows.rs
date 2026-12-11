//! Forge windows, ported from `apps/forge/electron/main/window-manager.ts`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Emitter, EventTarget, Manager, Runtime, WebviewUrl, WebviewWindow};
use tauri::{WebviewWindowBuilder, WindowEvent};
use url::Url;

use crate::bridge::{BridgeError, HostWindows, WINDOW_LABEL_PREFIX, ZoomChange};
use crate::contract::{ThemeSource, is_route_path};
use crate::events::{HOST_EVENT, HostEvent};
use crate::load_failure::LoadFailures;
use crate::navigation::{NavigationDecision, classify_navigation, classify_webview_navigation};
use crate::window_state::{self, Rectangle, WindowState, WindowStateStore};

/// Opens a URL in the default browser; injected so tests never launch one.
pub type ExternalOpener = Arc<dyn Fn(&str) + Send + Sync>;
/// Current display work areas in logical pixels; injected for the mock runtime.
pub type WorkAreas = Arc<dyn Fn() -> Vec<Rectangle> + Send + Sync>;

/// Host services a window manager depends on, injectable for the mock runtime.
pub struct WindowEnvironment {
    pub open_external: ExternalOpener,
    pub work_areas: WorkAreas,
    /// Applies the macOS sidebar material; requires a real native window.
    pub vibrancy: bool,
    /// Identifies the desktop host to the application origin (see
    /// [`crate::host_user_agent`]); `None` keeps the webview default.
    pub user_agent: Option<String>,
    /// Offers Retry / Close Window when a page fails to load; requires a real
    /// WKWebView, so the mock runtime passes `None`.
    pub load_failures: Option<Arc<LoadFailures>>,
}

/// Work areas of every connected display, in logical pixels.
pub fn monitor_work_areas<R: Runtime>(app: &AppHandle<R>) -> Vec<Rectangle> {
    app.available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|monitor| {
            let scale = monitor.scale_factor();
            let area = monitor.work_area();
            Rectangle {
                x: f64::from(area.position.x) / scale,
                y: f64::from(area.position.y) / scale,
                width: f64::from(area.size.width) / scale,
                height: f64::from(area.size.height) / scale,
            }
        })
        .collect()
}

const BRIDGE_SCRIPT: &str = include_str!("../bridge/forge-desktop-bridge.js");

/// The injected bridge with its trusted origin and platform filled in.
pub fn bridge_script(app_origin: &str, platform: &str) -> String {
    let quote = |value: &str| serde_json::to_string(value).expect("string serializes");
    BRIDGE_SCRIPT
        .replacen("\"__FORGE_APP_ORIGIN__\"", &quote(app_origin), 1)
        .replacen("\"__FORGE_HOST_PLATFORM__\"", &quote(platform), 1)
}

/// Electron's zoom role steps by half a level; each level scales by 1.2.
fn zoom_factor(level: i32) -> f64 {
    1.2_f64.powf(f64::from(level) / 2.0)
}

pub struct WindowManager<R: Runtime> {
    app: AppHandle<R>,
    app_origin: String,
    development: bool,
    script: String,
    store: WindowStateStore,
    environment: WindowEnvironment,
    next_id: AtomicU64,
    /// Creation order, so "first window" matches Electron's `Set` iteration.
    labels: Mutex<Vec<String>>,
    zoom_levels: Mutex<HashMap<String, i32>>,
    theme: Mutex<ThemeSource>,
    this: Weak<Self>,
}

impl<R: Runtime> WindowManager<R> {
    pub fn new(
        app: AppHandle<R>,
        app_origin: String,
        development: bool,
        store: WindowStateStore,
        environment: WindowEnvironment,
    ) -> Arc<Self> {
        let platform = if cfg!(target_os = "macos") {
            "macos"
        } else {
            "web"
        };
        let script = bridge_script(&app_origin, platform);
        Arc::new_cyclic(|this| Self {
            app,
            app_origin,
            development,
            script,
            store,
            environment,
            next_id: AtomicU64::new(1),
            labels: Mutex::new(Vec::new()),
            zoom_levels: Mutex::new(HashMap::new()),
            theme: Mutex::new(ThemeSource::System),
            this: this.clone(),
        })
    }

    pub fn app_origin(&self) -> &str {
        &self.app_origin
    }

    fn route_url(&self, route: &str) -> Result<Url, BridgeError> {
        if !is_route_path(route) {
            return Err(BridgeError::Invalid(
                "Expected a canonical Forge route".into(),
            ));
        }
        Url::parse(&self.app_origin)
            .and_then(|origin| origin.join(route))
            .map_err(BridgeError::native)
    }

    pub fn create(&self, route: &str) -> Result<WebviewWindow<R>, BridgeError> {
        self.create_with(route, None)
    }

    /// Creates a window whose first page loads only after `prepare` ran on it,
    /// so session cookies can be restored before the renderer's first request.
    pub fn create_prepared(
        &self,
        route: &str,
        prepare: impl FnOnce(&WebviewWindow<R>),
    ) -> Result<WebviewWindow<R>, BridgeError> {
        let url = self.route_url(route)?;
        let window = self.create_with(route, Some("about:blank".parse().expect("valid URL")))?;
        prepare(&window);
        window.navigate(url).map_err(BridgeError::native)?;
        Ok(window)
    }

    fn create_with(
        &self,
        route: &str,
        initial: Option<Url>,
    ) -> Result<WebviewWindow<R>, BridgeError> {
        let target = self.route_url(route)?;
        // A failure of the first page must reach the prompt, so a watched window
        // starts blank and loads its route once the observer is attached.
        let watched = self.environment.load_failures.is_some();
        let deferred = initial.is_none() && watched;
        let url = match initial {
            Some(url) => url,
            None if watched => "about:blank".parse().expect("valid URL"),
            None => target.clone(),
        };
        let label = format!(
            "{WINDOW_LABEL_PREFIX}{}",
            self.next_id.fetch_add(1, Ordering::Relaxed)
        );
        let saved = self.store.load();
        let bounds =
            window_state::restore_visible_bounds(saved.bounds, &(self.environment.work_areas)());

        let navigation_origin = self.app_origin.clone();
        let navigation_opener = Arc::clone(&self.environment.open_external);
        let popup_origin = self.app_origin.clone();
        let popup_opener = Arc::clone(&self.environment.open_external);
        let manager = self.this.clone();

        let mut builder = WebviewWindowBuilder::new(&self.app, &label, WebviewUrl::External(url))
            .title("Forge")
            .inner_size(window_state::DEFAULT_WIDTH, window_state::DEFAULT_HEIGHT)
            .min_inner_size(window_state::MIN_WIDTH, window_state::MIN_HEIGHT)
            .maximized(saved.maximized == Some(true))
            .devtools(self.development)
            .initialization_script(&self.script)
            .on_navigation(move |target| {
                match classify_webview_navigation(target.as_str(), &navigation_origin) {
                    NavigationDecision::Allow => true,
                    NavigationDecision::OpenExternal(url) => {
                        navigation_opener(&url);
                        false
                    }
                    NavigationDecision::Deny => false,
                }
            })
            .on_new_window(move |target, _features| {
                match classify_navigation(target.as_str(), &popup_origin) {
                    NavigationDecision::Allow => {
                        let mut route = target.path().to_string();
                        if let Some(query) = target.query() {
                            route.push('?');
                            route.push_str(query);
                        }
                        if let Some(fragment) = target.fragment() {
                            route.push('#');
                            route.push_str(fragment);
                        }
                        if let Some(manager) = manager.upgrade() {
                            // Creating a window inside WebKit's delegate callback can
                            // re-enter the event loop; defer it to the next turn.
                            tauri::async_runtime::spawn(async move {
                                let _ = manager.create(&route);
                            });
                        }
                    }
                    NavigationDecision::OpenExternal(url) => popup_opener(&url),
                    NavigationDecision::Deny => {}
                }
                NewWindowResponse::Deny
            });
        if let Some(user_agent) = &self.environment.user_agent {
            builder = builder.user_agent(user_agent);
        }
        if let Some(bounds) = bounds {
            builder = builder
                .position(bounds.x, bounds.y)
                .inner_size(bounds.width, bounds.height);
        }
        builder = self.native_chrome(builder);

        let window = builder.build().map_err(BridgeError::native)?;
        self.labels.lock().expect("labels lock").push(label.clone());
        self.watch(&window);
        if let Some(failures) = &self.environment.load_failures {
            self.watch_load_failures(&window, failures);
        }
        if deferred {
            window.navigate(target).map_err(BridgeError::native)?;
        }
        Ok(window)
    }

    /// Sends this window's main-frame load failures to `failures`. The prompt
    /// blocks, so it runs off the main thread.
    #[cfg(target_os = "macos")]
    fn watch_load_failures(&self, window: &WebviewWindow<R>, failures: &Arc<LoadFailures>) {
        use crate::load_failure::{TauriFailedWindow, webkit};
        let failures = Arc::clone(failures);
        let app = self.app.clone();
        let app_origin = self.app_origin.clone();
        let label = window.label().to_string();
        let observed = label.clone();
        let observer: crate::load_failure::Observer = Arc::new(move |failure| {
            let failures = Arc::clone(&failures);
            let window = TauriFailedWindow {
                app: app.clone(),
                label: label.clone(),
                app_origin: app_origin.clone(),
            };
            tauri::async_runtime::spawn_blocking(move || {
                failures.handle(&window.label, &failure, &window);
            });
        });
        let _ = window.with_webview(move |webview| {
            webkit::observe(webview.inner(), &observed, observer);
        });
    }

    #[cfg(not(target_os = "macos"))]
    fn watch_load_failures(&self, _window: &WebviewWindow<R>, _failures: &Arc<LoadFailures>) {}

    #[cfg(target_os = "macos")]
    fn native_chrome<'a>(
        &self,
        builder: WebviewWindowBuilder<'a, R, AppHandle<R>>,
    ) -> WebviewWindowBuilder<'a, R, AppHandle<R>> {
        use tauri::utils::config::WindowEffectsConfig;
        use tauri::window::{Effect, EffectState};
        let (x, y) = window_state::TRAFFIC_LIGHT_POSITION;
        // The native sidebar material shows through transparent web surfaces.
        let builder = builder
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true)
            .traffic_light_position(tauri::LogicalPosition::new(x, y))
            .transparent(true);
        if !self.environment.vibrancy {
            return builder;
        }
        builder.effects(WindowEffectsConfig {
            effects: vec![Effect::Sidebar],
            state: Some(EffectState::FollowsWindowActiveState),
            radius: None,
            color: None,
            interactive: false,
        })
    }

    #[cfg(not(target_os = "macos"))]
    fn native_chrome<'a>(
        &self,
        builder: WebviewWindowBuilder<'a, R, AppHandle<R>>,
    ) -> WebviewWindowBuilder<'a, R, AppHandle<R>> {
        // The window's own theme is unknown until it exists; `repaint` corrects
        // a system-dark window once the first theme event arrives.
        let source = *self.theme.lock().expect("theme lock");
        let color = window_state::host_window_background(source, false, false).unwrap_or("#ffffff");
        builder.background_color(parse_hex_color(color))
    }

    fn watch(&self, window: &WebviewWindow<R>) {
        let manager = self.this.clone();
        let tracked = window.clone();
        window.on_window_event(move |event| {
            let Some(manager) = manager.upgrade() else {
                return;
            };
            match event {
                WindowEvent::CloseRequested { .. } => manager.remember_geometry(&tracked),
                WindowEvent::Destroyed => {
                    #[cfg(target_os = "macos")]
                    crate::load_failure::webkit::forget(tracked.label());
                    manager.forget(tracked.label());
                }
                WindowEvent::ThemeChanged(_) => manager.repaint(),
                _ => {}
            }
        });
    }

    fn remember_geometry(&self, window: &WebviewWindow<R>) {
        if window.is_fullscreen().unwrap_or(false) {
            return;
        }
        let maximized = window.is_maximized().unwrap_or(false);
        let mut state = WindowState {
            maximized: Some(maximized),
            ..self.store.load()
        };
        if !maximized {
            let scale = window.scale_factor().unwrap_or(1.0);
            if let (Ok(position), Ok(size)) = (window.outer_position(), window.inner_size()) {
                let position = position.to_logical::<f64>(scale);
                let size = size.to_logical::<f64>(scale);
                state.bounds = Some(Rectangle {
                    x: position.x,
                    y: position.y,
                    width: size.width,
                    height: size.height,
                });
            }
        }
        let _ = self.store.save(&state);
    }

    fn forget(&self, label: &str) {
        self.labels
            .lock()
            .expect("labels lock")
            .retain(|known| known != label);
        self.zoom_levels.lock().expect("zoom lock").remove(label);
    }

    pub fn windows(&self) -> Vec<WebviewWindow<R>> {
        let labels = self.labels.lock().expect("labels lock").clone();
        labels
            .iter()
            .filter_map(|label| self.app.get_webview_window(label))
            .collect()
    }

    pub fn focused(&self) -> Option<WebviewWindow<R>> {
        let windows = self.windows();
        windows
            .iter()
            .find(|window| window.is_focused().unwrap_or(false))
            .or_else(|| windows.first())
            .cloned()
    }

    /// Remembers the renderer's theme choice for opaque (non-macOS) chrome.
    pub fn set_theme_source(&self, source: ThemeSource) {
        *self.theme.lock().expect("theme lock") = source;
        self.repaint();
    }

    fn repaint(&self) {
        let source = *self.theme.lock().expect("theme lock");
        for window in self.windows() {
            let prefers_dark = matches!(window.theme(), Ok(tauri::Theme::Dark));
            if let Some(color) = window_state::host_window_background(
                source,
                prefers_dark,
                cfg!(target_os = "macos"),
            ) {
                let _ = window.set_background_color(Some(parse_hex_color(color)));
            }
        }
    }

    fn reveal(window: &WebviewWindow<R>) {
        if window.is_minimized().unwrap_or(false) {
            let _ = window.unminimize();
        }
        let _ = window.show();
        let _ = window.set_focus();
    }

    fn emit(&self, label: &str, event: &HostEvent) {
        let target = EventTarget::WebviewWindow {
            label: label.to_string(),
        };
        let _ = self.app.emit_to(target, HOST_EVENT, event);
    }
}

fn parse_hex_color(value: &str) -> tauri::window::Color {
    let channel =
        |range: std::ops::Range<usize>| u8::from_str_radix(&value[range], 16).unwrap_or(255);
    tauri::window::Color(channel(1..3), channel(3..5), channel(5..7), 255)
}

impl<R: Runtime> HostWindows for WindowManager<R> {
    fn open(&self, route: &str) -> Result<(), BridgeError> {
        self.create(route).map(|_| ())
    }

    fn navigate(&self, route: &str) -> Result<(), BridgeError> {
        let url = self.route_url(route)?;
        match self.focused() {
            None => self.create(route).map(|_| ()),
            Some(window) => {
                Self::reveal(&window);
                window.navigate(url).map_err(BridgeError::native)
            }
        }
    }

    fn focus_or_create(&self) -> Result<(), BridgeError> {
        let window = match self.focused() {
            Some(window) => window,
            None => self.create("/")?,
        };
        Self::reveal(&window);
        Ok(())
    }

    fn has_windows(&self) -> bool {
        !self.windows().is_empty()
    }

    fn has_window(&self, label: &str) -> bool {
        self.windows().iter().any(|window| window.label() == label)
    }

    fn emit_to(&self, label: &str, event: &HostEvent) {
        self.emit(label, event);
    }

    fn broadcast(&self, event: &HostEvent) {
        for window in self.windows() {
            self.emit(window.label(), event);
        }
    }

    fn broadcast_except(&self, event: &HostEvent, label: &str) {
        for window in self.windows() {
            if window.label() != label {
                self.emit(window.label(), event);
            }
        }
    }

    fn send_to_focused(&self, event: &HostEvent) {
        if let Some(window) = self.focused() {
            self.emit(window.label(), event);
        }
    }

    fn close_focused(&self) {
        if let Some(window) = self.focused() {
            let _ = window.close();
        }
    }

    fn reload_focused(&self) {
        if let Some(window) = self.focused() {
            let _ = window.reload();
        }
    }

    fn zoom_focused(&self, change: ZoomChange) {
        let Some(window) = self.focused() else { return };
        let level = {
            let mut levels = self.zoom_levels.lock().expect("zoom lock");
            let level = levels.entry(window.label().to_string()).or_insert(0);
            *level = match change {
                ZoomChange::Reset => 0,
                ZoomChange::In => (*level + 1).min(18),
                ZoomChange::Out => (*level - 1).max(-16),
            };
            *level
        };
        let _ = window.set_zoom(zoom_factor(level));
    }

    fn toggle_devtools_focused(&self) {
        if !self.development {
            return;
        }
        #[cfg(debug_assertions)]
        if let Some(window) = self.focused() {
            if window.is_devtools_open() {
                window.close_devtools();
            } else {
                window.open_devtools();
            }
        }
    }

    fn focused_url(&self) -> Option<Url> {
        self.focused().and_then(|window| window.url().ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_the_bridge_placeholders_with_json_strings() {
        let script = bridge_script("https://forge.example", "macos");
        assert!(script.contains(r#"const appOrigin = "https://forge.example""#));
        assert!(script.contains(r#"const hostPlatform = "macos""#));
        assert!(!script.contains("__FORGE_APP_ORIGIN__"));
        let hostile = bridge_script("https://x\"; alert(1); \"", "web");
        assert!(hostile.contains(r#"const appOrigin = "https://x\"; alert(1); \"""#));
    }

    #[test]
    fn steps_zoom_like_electron() {
        assert!((zoom_factor(0) - 1.0).abs() < f64::EPSILON);
        assert!((zoom_factor(2) - 1.2).abs() < 1e-9);
        assert!((zoom_factor(-2) - 1.0 / 1.2).abs() < 1e-9);
    }
}
