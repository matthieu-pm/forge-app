//! OS effects behind [`NativeEffects`], using Tauri and macOS APIs.

use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
#[cfg(target_os = "macos")]
use std::sync::atomic::Ordering;

use tauri::{AppHandle, Runtime};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_opener::OpenerExt;

use crate::bridge::{BridgeError, HostWindows, NativeEffects};
use crate::contract::{Notification, ThemeSource};
use crate::windows::WindowManager;

/// Notifications with a route wait on a thread for the click; cap the waiters so
/// a notification burst cannot exhaust threads. Beyond the cap they still show.
#[cfg(target_os = "macos")]
const MAX_CLICK_WAITERS: usize = 32;

pub struct TauriEffects<R: Runtime> {
    app: AppHandle<R>,
    windows: Arc<WindowManager<R>>,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    click_waiters: Arc<AtomicUsize>,
}

impl<R: Runtime> TauriEffects<R> {
    pub fn new(app: AppHandle<R>, windows: Arc<WindowManager<R>>) -> Self {
        #[cfg(target_os = "macos")]
        {
            // Attribute notifications to the bundle; harmless when unbundled.
            let identifier = app.config().identifier.clone();
            let _ = mac_notification_sys::set_application(&identifier);
        }
        Self {
            app,
            windows,
            click_waiters: Arc::new(AtomicUsize::new(0)),
        }
    }
}

/// Opens an already-validated URL in the default browser.
pub fn open_in_browser<R: Runtime>(app: &AppHandle<R>, url: &str) -> Result<(), BridgeError> {
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(BridgeError::native)
}

impl<R: Runtime> NativeEffects for TauriEffects<R> {
    fn copy_text(&self, text: &str) -> Result<(), BridgeError> {
        self.app
            .clipboard()
            .write_text(text.to_string())
            .map_err(BridgeError::native)
    }

    fn open_external(&self, url: &str) -> Result<(), BridgeError> {
        open_in_browser(&self.app, url)
    }

    /// macOS badges are application-wide; any Forge window can set them.
    fn set_unread_count(&self, count: i64) -> Result<(), BridgeError> {
        let Some(window) = self.windows.windows().into_iter().next() else {
            return Ok(());
        };
        window
            .set_badge_count((count > 0).then_some(count))
            .map_err(BridgeError::native)
    }

    fn set_theme_source(&self, source: ThemeSource) -> Result<(), BridgeError> {
        self.app.set_theme(match source {
            ThemeSource::System => None,
            ThemeSource::Light => Some(tauri::Theme::Light),
            ThemeSource::Dark => Some(tauri::Theme::Dark),
        });
        self.windows.set_theme_source(source);
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn show_notification(&self, notification: Notification) -> Result<(), BridgeError> {
        let windows = Arc::clone(&self.windows);
        let waiters = Arc::clone(&self.click_waiters);
        let wait_for_click = notification.path.is_some()
            && waiters.fetch_add(1, Ordering::SeqCst) < MAX_CLICK_WAITERS;
        if notification.path.is_some() && !wait_for_click {
            waiters.fetch_sub(1, Ordering::SeqCst);
        }
        std::thread::Builder::new()
            .name("forge-notification".into())
            .spawn(move || {
                let response = mac_notification_sys::Notification::new()
                    .title(&notification.title)
                    .message(&notification.body)
                    .wait_for_click(wait_for_click)
                    .send();
                if wait_for_click {
                    waiters.fetch_sub(1, Ordering::SeqCst);
                }
                if let (Ok(mac_notification_sys::NotificationResponse::Click), Some(path)) =
                    (response, notification.path)
                {
                    let _ = windows.navigate(&path);
                }
            })
            .map(|_| ())
            .map_err(BridgeError::native)
    }

    /// Electron returns silently when notifications are unsupported.
    #[cfg(not(target_os = "macos"))]
    fn show_notification(&self, _notification: Notification) -> Result<(), BridgeError> {
        Ok(())
    }
}
