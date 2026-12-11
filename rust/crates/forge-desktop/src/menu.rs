//! The application menu, ported from `apps/forge/electron/main/menu.ts`.
//! Electron roles map to Tauri predefined items; Forge's own items are listed
//! in [`CUSTOM_ITEMS`] so their ids, labels and shortcuts are testable.

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Runtime};

use crate::bridge::{HostWindows, NativeEffects, Updates, ZoomChange};
use crate::events::{HostCommand, HostEvent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    CheckForUpdates,
    Renderer(HostCommand),
    NewWindow,
    CloseWindow,
    Reload,
    Zoom(ZoomChange),
    ToggleDevTools,
    OpenInBrowser,
}

#[derive(Clone, Copy, Debug)]
pub struct CustomItem {
    pub id: &'static str,
    pub label: &'static str,
    pub accelerator: Option<&'static str>,
    pub action: MenuAction,
}

const fn item(
    id: &'static str,
    label: &'static str,
    accelerator: Option<&'static str>,
    action: MenuAction,
) -> CustomItem {
    CustomItem {
        id,
        label,
        accelerator,
        action,
    }
}

pub const CUSTOM_ITEMS: &[CustomItem] = &[
    item(
        "check-for-updates",
        "Check for Updates…",
        None,
        MenuAction::CheckForUpdates,
    ),
    item(
        "open-preferences",
        "Settings…",
        Some("CmdOrCtrl+,"),
        MenuAction::Renderer(HostCommand::OpenPreferences),
    ),
    item(
        "new-tab",
        "New Tab",
        Some("CmdOrCtrl+T"),
        MenuAction::Renderer(HostCommand::NewTab),
    ),
    item(
        "close-tab",
        "Close Tab",
        Some("CmdOrCtrl+W"),
        MenuAction::Renderer(HostCommand::CloseTab),
    ),
    item(
        "new-window",
        "New Window",
        Some("CmdOrCtrl+N"),
        MenuAction::NewWindow,
    ),
    item(
        "close-window",
        "Close Window",
        Some("CmdOrCtrl+Shift+W"),
        MenuAction::CloseWindow,
    ),
    item(
        "tab-back",
        "Back",
        Some("CmdOrCtrl+["),
        MenuAction::Renderer(HostCommand::TabBack),
    ),
    item(
        "tab-forward",
        "Forward",
        Some("CmdOrCtrl+]"),
        MenuAction::Renderer(HostCommand::TabForward),
    ),
    item("reload", "Reload", Some("CmdOrCtrl+R"), MenuAction::Reload),
    item(
        "reset-zoom",
        "Actual Size",
        Some("CmdOrCtrl+0"),
        MenuAction::Zoom(ZoomChange::Reset),
    ),
    item(
        "zoom-in",
        "Zoom In",
        Some("CmdOrCtrl+Plus"),
        MenuAction::Zoom(ZoomChange::In),
    ),
    item(
        "zoom-out",
        "Zoom Out",
        Some("CmdOrCtrl+-"),
        MenuAction::Zoom(ZoomChange::Out),
    ),
    item(
        "toggle-devtools",
        "Toggle Developer Tools",
        Some("Alt+CmdOrCtrl+I"),
        MenuAction::ToggleDevTools,
    ),
    item(
        "open-in-browser",
        "Open Current Page in Browser",
        None,
        MenuAction::OpenInBrowser,
    ),
];

pub fn action_for(id: &str) -> Option<MenuAction> {
    CUSTOM_ITEMS
        .iter()
        .find(|item| item.id == id)
        .map(|item| item.action)
}

pub fn dispatch(
    action: MenuAction,
    windows: &dyn HostWindows,
    effects: &dyn NativeEffects,
    updates: &dyn Updates,
) {
    match action {
        MenuAction::CheckForUpdates => updates.check(),
        MenuAction::Renderer(command) => windows.send_to_focused(&HostEvent::Command { command }),
        MenuAction::NewWindow => {
            let _ = windows.open("/");
        }
        MenuAction::CloseWindow => windows.close_focused(),
        MenuAction::Reload => windows.reload_focused(),
        MenuAction::Zoom(change) => windows.zoom_focused(change),
        MenuAction::ToggleDevTools => windows.toggle_devtools_focused(),
        MenuAction::OpenInBrowser => {
            if let Some(url) = windows.focused_url() {
                let _ = effects.open_external(url.as_str());
            }
        }
    }
}

fn custom<R: Runtime>(app: &AppHandle<R>, id: &str) -> tauri::Result<MenuItem<R>> {
    let item = CUSTOM_ITEMS
        .iter()
        .find(|item| item.id == id)
        .expect("menu item is declared");
    MenuItem::with_id(app, item.id, item.label, true, item.accelerator)
}

/// Builds the macOS menu bar. Must run on the main thread.
pub fn build<R: Runtime>(app: &AppHandle<R>, development: bool) -> tauri::Result<Menu<R>> {
    let separator = || PredefinedMenuItem::separator(app);

    let application = Submenu::with_items(
        app,
        "Forge",
        true,
        &[
            &PredefinedMenuItem::about(app, None, None)?,
            &custom(app, "check-for-updates")?,
            &separator()?,
            &custom(app, "open-preferences")?,
            &separator()?,
            &PredefinedMenuItem::services(app, None)?,
            &separator()?,
            &PredefinedMenuItem::hide(app, None)?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::show_all(app, None)?,
            &separator()?,
            &PredefinedMenuItem::quit(app, None)?,
        ],
    )?;
    let file = Submenu::with_items(
        app,
        "File",
        true,
        &[
            &custom(app, "new-tab")?,
            &custom(app, "close-tab")?,
            &separator()?,
            &custom(app, "new-window")?,
            &custom(app, "close-window")?,
        ],
    )?;
    let edit = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &separator()?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::paste_and_match_style(app, None)?,
            &PredefinedMenuItem::delete(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;
    let view = Submenu::with_items(
        app,
        "View",
        true,
        &[
            &custom(app, "tab-back")?,
            &custom(app, "tab-forward")?,
            &custom(app, "reload")?,
            &separator()?,
            &custom(app, "reset-zoom")?,
            &custom(app, "zoom-in")?,
            &custom(app, "zoom-out")?,
            &separator()?,
            &PredefinedMenuItem::fullscreen(app, None)?,
        ],
    )?;
    if development {
        view.append(&custom(app, "toggle-devtools")?)?;
    }
    let window = Submenu::with_items(
        app,
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::maximize(app, None)?,
            &separator()?,
            &PredefinedMenuItem::bring_all_to_front(app, None)?,
        ],
    )?;
    let help = Submenu::with_items(app, "Help", true, &[&custom(app, "open-in-browser")?])?;
    #[cfg(target_os = "macos")]
    {
        window.set_as_windows_menu_for_nsapp()?;
        help.set_as_help_menu_for_nsapp()?;
    }

    Menu::with_items(app, &[&application, &file, &edit, &view, &window, &help])
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::bridge::BridgeError;
    use crate::contract::{Notification, ThemeSource};

    #[test]
    fn keeps_electron_shortcuts_for_forge_commands() {
        let shortcut = |id| {
            CUSTOM_ITEMS
                .iter()
                .find(|item| item.id == id)
                .unwrap()
                .accelerator
        };
        assert_eq!(shortcut("open-preferences"), Some("CmdOrCtrl+,"));
        assert_eq!(shortcut("new-tab"), Some("CmdOrCtrl+T"));
        assert_eq!(shortcut("close-tab"), Some("CmdOrCtrl+W"));
        assert_eq!(shortcut("new-window"), Some("CmdOrCtrl+N"));
        assert_eq!(shortcut("close-window"), Some("CmdOrCtrl+Shift+W"));
        assert_eq!(shortcut("tab-back"), Some("CmdOrCtrl+["));
        assert_eq!(shortcut("tab-forward"), Some("CmdOrCtrl+]"));
        let mut ids: Vec<_> = CUSTOM_ITEMS.iter().map(|item| item.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), CUSTOM_ITEMS.len(), "menu ids are unique");
    }

    #[derive(Default)]
    struct Recorder {
        calls: Mutex<Vec<String>>,
    }

    impl Recorder {
        fn push(&self, call: impl Into<String>) {
            self.calls.lock().unwrap().push(call.into());
        }
    }

    impl HostWindows for Recorder {
        fn open(&self, route: &str) -> Result<(), BridgeError> {
            self.push(format!("open {route}"));
            Ok(())
        }
        fn navigate(&self, route: &str) -> Result<(), BridgeError> {
            self.push(format!("navigate {route}"));
            Ok(())
        }
        fn focus_or_create(&self) -> Result<(), BridgeError> {
            Ok(())
        }
        fn has_windows(&self) -> bool {
            true
        }
        fn has_window(&self, _: &str) -> bool {
            true
        }
        fn emit_to(&self, _: &str, _: &HostEvent) {}
        fn broadcast(&self, _: &HostEvent) {}
        fn broadcast_except(&self, _: &HostEvent, _: &str) {}
        fn send_to_focused(&self, event: &HostEvent) {
            self.push(serde_json::to_string(event).unwrap());
        }
        fn close_focused(&self) {
            self.push("close");
        }
        fn reload_focused(&self) {
            self.push("reload");
        }
        fn zoom_focused(&self, change: ZoomChange) {
            self.push(format!("zoom {change:?}"));
        }
        fn toggle_devtools_focused(&self) {
            self.push("devtools");
        }
        fn focused_url(&self) -> Option<url::Url> {
            Some("https://forge.example/inbox".parse().unwrap())
        }
    }

    impl NativeEffects for Recorder {
        fn copy_text(&self, _: &str) -> Result<(), BridgeError> {
            Ok(())
        }
        fn open_external(&self, url: &str) -> Result<(), BridgeError> {
            self.push(format!("external {url}"));
            Ok(())
        }
        fn set_unread_count(&self, _: i64) -> Result<(), BridgeError> {
            Ok(())
        }
        fn set_theme_source(&self, _: ThemeSource) -> Result<(), BridgeError> {
            Ok(())
        }
        fn show_notification(&self, _: Notification) -> Result<(), BridgeError> {
            Ok(())
        }
    }

    impl Updates for Recorder {
        fn supported(&self) -> bool {
            false
        }
        fn check(&self) {
            self.push("check-for-updates");
        }
    }

    #[test]
    fn dispatches_every_custom_item() {
        let recorder = Recorder::default();
        for item in CUSTOM_ITEMS {
            dispatch(
                action_for(item.id).unwrap(),
                &recorder,
                &recorder,
                &recorder,
            );
        }
        assert_eq!(
            *recorder.calls.lock().unwrap(),
            [
                "check-for-updates",
                r#"{"type":"command","command":"open-preferences"}"#,
                r#"{"type":"command","command":"new-tab"}"#,
                r#"{"type":"command","command":"close-tab"}"#,
                "open /",
                "close",
                r#"{"type":"command","command":"tab-back"}"#,
                r#"{"type":"command","command":"tab-forward"}"#,
                "reload",
                "zoom Reset",
                "zoom In",
                "zoom Out",
                "devtools",
                "external https://forge.example/inbox",
            ]
        );
        assert_eq!(action_for("unknown"), None);
    }
}
