//! Forge macOS host on Tauri. Loads the approved HTTPS application origin and
//! implements the existing `ForgeHost` / `window.forgeDesktop` bridge with
//! Tauri commands and events, so the React UI is unchanged.

pub mod bridge;
pub mod command_names;
pub mod contract;
pub mod events;
pub mod menu;
pub mod native;
pub mod navigation;
pub mod origin;
pub mod window_state;
pub mod windows;

#[cfg(test)]
mod ipc_tests;

use std::sync::{Arc, Mutex};

use tauri::ipc::CapabilityBuilder;
use tauri::{AppHandle, Manager, RunEvent, Runtime};

use crate::bridge::{
    Bridge, HostWindows, NoUpdates, UnavailableAuth, UnavailableLocalRuntimes, WINDOW_LABEL_PREFIX,
};
use crate::command_names::COMMANDS;
use crate::native::TauriEffects;
use crate::navigation::{deep_link_from_arguments, route_from_deep_link};
use crate::window_state::WindowStateStore;
use crate::windows::{ExternalOpener, WindowEnvironment, WindowManager, monitor_work_areas};

/// The renderer's application origin: the approved HTTPS origin embedded at
/// build time for packaged apps, or the local development server.
pub fn resolve_app_origin(development: bool) -> Result<String, String> {
    if development {
        let value = std::env::var(origin::DEV_ORIGIN_ENV)
            .unwrap_or_else(|_| origin::DEVELOPMENT_ORIGIN.into());
        return origin::normalize_development_origin(&value);
    }
    origin::validate_app_origin(
        option_env!("FORGE_DESKTOP_APP_ORIGIN")
            .unwrap_or_default()
            .trim(),
    )
}

/// The Tauri ACL permission generated for a bridge command.
pub fn permission_for(command: &str) -> String {
    format!("allow-{}", command.replace('_', "-"))
}

/// Grants the bridge commands and event subscription to Forge windows, and
/// only while they show the application origin. No other origin, and not the
/// bundled placeholder page, may reach native code.
pub fn application_capability(app_origin: &str) -> CapabilityBuilder {
    let mut capability = CapabilityBuilder::new("forge-application-origin")
        .remote(format!("{app_origin}/*"))
        .local(false)
        .window(format!("{WINDOW_LABEL_PREFIX}*"))
        .permission("core:event:allow-listen")
        .permission("core:event:allow-unlisten");
    for command in COMMANDS {
        capability = capability.permission(permission_for(command));
    }
    capability
}

/// Deep links that arrive before the first window exists.
#[derive(Default)]
struct PendingRoutes(Mutex<Vec<String>>);

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn handle_deep_link<R: Runtime>(app: &AppHandle<R>, link: &str) {
    let Some(route) = route_from_deep_link(link) else {
        return;
    };
    match app.try_state::<Bridge>() {
        Some(bridge) => {
            let _ = bridge.windows.navigate(&route);
        }
        None => app
            .state::<PendingRoutes>()
            .0
            .lock()
            .expect("routes lock")
            .push(route),
    }
}

pub fn run() {
    let development = tauri::is_dev();
    let app_origin = resolve_app_origin(development).unwrap_or_else(|message| panic!("{message}"));

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .manage(PendingRoutes::default())
        .invoke_handler(forge_command_handler!())
        .menu(move |app| menu::build(app, development))
        .on_menu_event(|app, event| {
            let Some(action) = menu::action_for(event.id().as_ref()) else {
                return;
            };
            if let Some(bridge) = app.try_state::<Bridge>() {
                menu::dispatch(
                    action,
                    bridge.windows.as_ref(),
                    bridge.effects.as_ref(),
                    bridge.updates.as_ref(),
                );
            }
        })
        .setup(move |app| {
            app.add_capability(application_capability(&app_origin))?;
            let handle = app.handle().clone();
            let opener_handle = handle.clone();
            let opener: ExternalOpener = Arc::new(move |url| {
                let _ = native::open_in_browser(&opener_handle, url);
            });
            let monitors_handle = handle.clone();
            let environment = WindowEnvironment {
                open_external: opener,
                work_areas: Arc::new(move || monitor_work_areas(&monitors_handle)),
                vibrancy: true,
            };
            let store = WindowStateStore::new(&app.path().app_config_dir()?);
            let windows = WindowManager::new(
                handle.clone(),
                app_origin.clone(),
                development,
                store,
                environment,
            );
            let effects = TauriEffects::new(handle.clone(), Arc::clone(&windows));
            app.manage(Bridge {
                app_origin: app_origin.clone(),
                host_version: app.package_info().version.to_string(),
                effects: Arc::new(effects),
                windows: windows.clone(),
                auth: Arc::new(UnavailableAuth),
                runtimes: Arc::new(UnavailableLocalRuntimes),
                updates: Arc::new(NoUpdates),
            });

            let mut routes: Vec<String> = app
                .state::<PendingRoutes>()
                .0
                .lock()
                .expect("routes lock")
                .drain(..)
                .collect();
            if let Some(route) = deep_link_from_arguments(std::env::args())
                .and_then(|link| route_from_deep_link(&link))
            {
                routes.push(route);
            }
            let mut routes = routes.into_iter();
            windows.create(&routes.next().unwrap_or_else(|| "/".into()))?;
            for route in routes {
                windows.navigate(&route)?;
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building the Forge desktop host");

    app.run(|app, event| match event {
        #[cfg(target_os = "macos")]
        RunEvent::Opened { urls } => {
            for url in urls {
                handle_deep_link(app, url.as_str());
            }
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => {
            if let Some(bridge) = app.try_state::<Bridge>() {
                let _ = bridge.windows.focus_or_create();
            }
        }
        // Like Electron on macOS, closing the last window keeps Forge running.
        RunEvent::ExitRequested {
            api, code: None, ..
        } if cfg!(target_os = "macos") => {
            api.prevent_exit();
        }
        RunEvent::Exit => {
            if let Some(bridge) = app.try_state::<Bridge>() {
                bridge.runtimes.stop();
            }
        }
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_an_exact_https_application_origin() {
        assert_eq!(
            origin::validate_app_origin("https://app.forge.com/").unwrap(),
            "https://app.forge.com"
        );
        assert!(origin::validate_app_origin("http://app.forge.com").is_err());
        assert!(origin::validate_app_origin("https://app.forge.com/path").is_err());
        assert!(origin::validate_app_origin("https://user@app.forge.com").is_err());
        assert!(origin::validate_app_origin("https://app.forge.com/?q=1").is_err());
        assert!(origin::validate_app_origin("").is_err());
    }

    #[test]
    fn preserves_a_safe_path_on_the_https_update_base_url() {
        assert_eq!(
            origin::validate_update_base_url("https://updates.forge.com/desktop/").unwrap(),
            "https://updates.forge.com/desktop"
        );
        assert!(origin::validate_update_base_url("http://updates.forge.com").is_err());
        assert!(
            origin::validate_update_base_url("https://updates.forge.com/desktop?channel=beta")
                .is_err()
        );
    }

    #[test]
    fn uses_the_local_server_in_development() {
        assert_eq!(
            origin::normalize_development_origin(origin::DEVELOPMENT_ORIGIN).unwrap(),
            "http://localhost:3000"
        );
        assert_eq!(
            origin::normalize_development_origin("http://127.0.0.1:4000/app").unwrap(),
            "http://127.0.0.1:4000"
        );
        assert!(origin::normalize_development_origin("forge://inbox").is_err());
    }

    #[test]
    fn names_one_permission_per_command() {
        assert_eq!(
            permission_for("forge_get_runtime"),
            "allow-forge-get-runtime"
        );
        let mut permissions: Vec<_> = COMMANDS
            .iter()
            .map(|command| permission_for(command))
            .collect();
        permissions.sort();
        permissions.dedup();
        assert_eq!(permissions.len(), COMMANDS.len());
    }
}
