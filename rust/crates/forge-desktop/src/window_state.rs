//! Window geometry and appearance rules, ported from
//! `apps/forge/electron/main/window-config.ts` and `appearance.ts`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::contract::ThemeSource;

pub const DEFAULT_WIDTH: f64 = 1280.0;
pub const DEFAULT_HEIGHT: f64 = 800.0;
pub const MIN_WIDTH: f64 = 720.0;
pub const MIN_HEIGHT: f64 = 520.0;
/// Aligns the traffic lights with the sidebar's 24px inset and the 48px title bar.
pub const TRAFFIC_LIGHT_POSITION: (f64, f64) = (24.0, 17.0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rectangle {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<Rectangle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maximized: Option<bool>,
}

/// Restores saved bounds only when they are sane and at least 64×64 px of the
/// window would be visible on a current display.
pub fn restore_visible_bounds(
    bounds: Option<Rectangle>,
    work_areas: &[Rectangle],
) -> Option<Rectangle> {
    let bounds = bounds?;
    let finite = [bounds.x, bounds.y, bounds.width, bounds.height]
        .iter()
        .all(|value| value.is_finite());
    if !finite || bounds.width < 320.0 || bounds.height < 240.0 {
        return None;
    }
    let visible = work_areas.iter().any(|area| {
        let overlap_width =
            (bounds.x + bounds.width).min(area.x + area.width) - bounds.x.max(area.x);
        let overlap_height =
            (bounds.y + bounds.height).min(area.y + area.height) - bounds.y.max(area.y);
        overlap_width >= 64.0 && overlap_height >= 64.0
    });
    visible.then_some(bounds)
}

/// Opaque window colour for platforms without vibrancy. macOS keeps the
/// transparent sidebar material instead and returns `None`.
pub fn host_window_background(
    source: ThemeSource,
    prefers_dark: bool,
    macos: bool,
) -> Option<&'static str> {
    if macos {
        return None;
    }
    let dark = source == ThemeSource::Dark || (source == ThemeSource::System && prefers_dark);
    Some(if dark { "#111111" } else { "#ffffff" })
}

/// Persists window geometry in a JSON file, like Electron's `conf` store.
#[derive(Clone, Debug)]
pub struct WindowStateStore {
    path: PathBuf,
}

impl WindowStateStore {
    pub fn new(directory: &Path) -> Self {
        Self {
            path: directory.join("window-state.json"),
        }
    }

    pub fn load(&self) -> WindowState {
        std::fs::read(&self.path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, state: &WindowState) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temporary = self.path.with_extension("json.tmp");
        std::fs::write(&temporary, serde_json::to_vec_pretty(state)?)?;
        std::fs::rename(temporary, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISPLAY: Rectangle = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1440.0,
        height: 900.0,
    };

    #[test]
    fn restores_visible_bounds() {
        let bounds = Rectangle {
            x: 100.0,
            y: 100.0,
            width: 1000.0,
            height: 700.0,
        };
        assert_eq!(
            restore_visible_bounds(Some(bounds), &[DISPLAY]),
            Some(bounds)
        );
    }

    #[test]
    fn rejects_offscreen_tiny_or_non_finite_bounds() {
        let offscreen = Rectangle {
            x: 5000.0,
            y: 5000.0,
            width: 1000.0,
            height: 700.0,
        };
        assert_eq!(restore_visible_bounds(Some(offscreen), &[DISPLAY]), None);
        let barely_visible = Rectangle {
            x: 1400.0,
            y: 0.0,
            width: 1000.0,
            height: 700.0,
        };
        assert_eq!(
            restore_visible_bounds(Some(barely_visible), &[DISPLAY]),
            None
        );
        let tiny = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 700.0,
        };
        assert_eq!(restore_visible_bounds(Some(tiny), &[DISPLAY]), None);
        let infinite = Rectangle {
            x: f64::NAN,
            ..DISPLAY
        };
        assert_eq!(restore_visible_bounds(Some(infinite), &[DISPLAY]), None);
        assert_eq!(restore_visible_bounds(None, &[DISPLAY]), None);
    }

    #[test]
    fn keeps_vibrancy_on_macos_and_paints_other_platforms() {
        assert_eq!(host_window_background(ThemeSource::Dark, false, true), None);
        assert_eq!(
            host_window_background(ThemeSource::Dark, false, false),
            Some("#111111")
        );
        assert_eq!(
            host_window_background(ThemeSource::System, true, false),
            Some("#111111")
        );
        assert_eq!(
            host_window_background(ThemeSource::System, false, false),
            Some("#ffffff")
        );
        assert_eq!(
            host_window_background(ThemeSource::Light, true, false),
            Some("#ffffff")
        );
    }

    #[test]
    fn persists_window_state_atomically() {
        let directory =
            std::env::temp_dir().join(format!("forge-desktop-state-{}", uuid::Uuid::new_v4()));
        let store = WindowStateStore::new(&directory);
        assert_eq!(store.load(), WindowState::default());
        let state = WindowState {
            bounds: Some(DISPLAY),
            maximized: Some(true),
        };
        store.save(&state).unwrap();
        assert_eq!(store.load(), state);
        std::fs::write(directory.join("window-state.json"), b"{not json").unwrap();
        assert_eq!(store.load(), WindowState::default());
        std::fs::remove_dir_all(directory).unwrap();
    }
}
