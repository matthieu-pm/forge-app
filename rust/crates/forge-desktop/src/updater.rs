//! Update checks against the Tauri feed from milestone 4e1, ported from
//! `apps/forge/electron/main/updater.ts`.
//!
//! Electron's Squirrel client reads `{base}/darwin/{arch}`; this host reads
//! `{base}/tauri/darwin/{{arch}}/{{current_version}}`, where Forge serves the
//! promoted release's signed `.app.tar.gz`. The feed decides what is offered:
//! pausing a release stops offering it, and promoting a fallback release offers
//! that version, older or not. The plugin config allows any version other than
//! the running one and requires each signature to name the version it was
//! signed for, so a tampered response cannot pair a version with another
//! release's bundle.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use tauri::{AppHandle, Runtime};

use crate::bridge::{HostWindows, Updates};
use crate::events::HostEvent;
use crate::origin;

/// Electron checks 30 seconds after launch, then every six hours.
pub const FIRST_CHECK_DELAY: Duration = Duration::from_secs(30);
pub const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdaterSettings {
    /// Feed URL with Tauri's `{{arch}}` and `{{current_version}}` placeholders.
    pub endpoint: String,
    pub pubkey: String,
}

/// The feed for an update base URL, next to Electron's `{base}/darwin/{arch}`.
pub fn feed_endpoint(base_url: &str) -> String {
    format!("{base_url}/tauri/darwin/{{{{arch}}}}/{{{{current_version}}}}")
}

/// Settings embedded at compile time. Development builds never update, as
/// Electron skips updates when the app is not packaged.
pub fn compiled_settings(development: bool) -> Result<Option<UpdaterSettings>, String> {
    if development {
        return Ok(None);
    }
    Ok(origin::validate_updater_settings(
        option_env!("FORGE_DESKTOP_UPDATE_BASE_URL"),
        option_env!("FORGE_DESKTOP_UPDATER_PUBKEY"),
    )?
    .map(|(base_url, pubkey)| UpdaterSettings {
        endpoint: feed_endpoint(&base_url),
        pubkey,
    }))
}

/// One release offered by the feed.
#[async_trait]
pub trait OfferedUpdate: Send + Sync {
    fn version(&self) -> String;
    /// Downloads, verifies the signature and replaces the installed app. The
    /// running process keeps its old code until it restarts.
    async fn install(&self) -> Result<(), String>;
}

#[async_trait]
pub trait UpdateFeed: Send + Sync {
    async fn check(&self) -> Result<Option<Box<dyn OfferedUpdate>>, String>;
}

/// Electron's "Forge update ready" message box and `quitAndInstall`.
pub trait RestartPrompt: Send + Sync {
    /// Blocks until the user answers; `true` means Restart.
    fn restart_now(&self, version: &str) -> bool;
    fn restart(&self);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckOutcome {
    /// Another check is still running.
    Busy,
    NotOffered,
    /// This version is already installed and waits for a restart.
    AlreadyInstalled(String),
    Installed {
        version: String,
        restarted: bool,
    },
    Failed(String),
}

#[derive(Default)]
struct CheckState {
    checking: bool,
    installed: Option<String>,
}

pub struct UpdateService {
    feed: Arc<dyn UpdateFeed>,
    windows: Arc<dyn HostWindows>,
    prompt: Arc<dyn RestartPrompt>,
    state: Mutex<CheckState>,
}

impl UpdateService {
    pub fn new(
        feed: Arc<dyn UpdateFeed>,
        windows: Arc<dyn HostWindows>,
        prompt: Arc<dyn RestartPrompt>,
    ) -> Arc<Self> {
        Arc::new(Self {
            feed,
            windows,
            prompt,
            state: Mutex::default(),
        })
    }

    pub async fn check_now(self: &Arc<Self>) -> CheckOutcome {
        {
            let mut state = self.state.lock().expect("update state lock");
            if state.checking {
                return CheckOutcome::Busy;
            }
            state.checking = true;
        }
        let outcome = self.check_once().await;
        self.state.lock().expect("update state lock").checking = false;
        if let CheckOutcome::Failed(message) = &outcome {
            eprintln!("Forge update failed: {message}");
        }
        outcome
    }

    async fn check_once(self: &Arc<Self>) -> CheckOutcome {
        let update = match self.feed.check().await {
            Ok(Some(update)) => update,
            Ok(None) => return CheckOutcome::NotOffered,
            Err(message) => return CheckOutcome::Failed(message),
        };
        let version = update.version();
        let installed = self
            .state
            .lock()
            .expect("update state lock")
            .installed
            .clone();
        if installed.as_deref() == Some(version.as_str()) {
            return CheckOutcome::AlreadyInstalled(version);
        }
        if let Err(message) = update.install().await {
            return CheckOutcome::Failed(message);
        }
        self.state.lock().expect("update state lock").installed = Some(version.clone());
        self.windows.broadcast(&HostEvent::UpdateReady {
            version: version.clone(),
        });
        let prompt = Arc::clone(&self.prompt);
        let asked = version.clone();
        let restarted = tauri::async_runtime::spawn_blocking(move || {
            let restart = prompt.restart_now(&asked);
            if restart {
                prompt.restart();
            }
            restart
        })
        .await
        .unwrap_or(false);
        CheckOutcome::Installed { version, restarted }
    }

    /// The launch check and the periodic checks.
    pub fn schedule(self: &Arc<Self>) {
        let service = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(FIRST_CHECK_DELAY).await;
            loop {
                service.check_now().await;
                tokio::time::sleep(CHECK_INTERVAL).await;
            }
        });
    }
}

/// The bridge and menu entry point: checks run in the background.
pub struct ScheduledUpdates(pub Arc<UpdateService>);

impl Updates for ScheduledUpdates {
    fn supported(&self) -> bool {
        true
    }

    fn check(&self) {
        let service = Arc::clone(&self.0);
        tauri::async_runtime::spawn(async move {
            service.check_now().await;
        });
    }
}

/// `tauri-plugin-updater` against the configured feed.
pub struct TauriFeed<R: Runtime> {
    app: AppHandle<R>,
    settings: UpdaterSettings,
    user_agent: String,
}

impl<R: Runtime> TauriFeed<R> {
    pub fn new(app: AppHandle<R>, settings: UpdaterSettings, user_agent: String) -> Self {
        Self {
            app,
            settings,
            user_agent,
        }
    }
}

struct TauriUpdate(tauri_plugin_updater::Update);

#[async_trait]
impl OfferedUpdate for TauriUpdate {
    fn version(&self) -> String {
        self.0.version.clone()
    }

    async fn install(&self) -> Result<(), String> {
        self.0
            .download_and_install(|_, _| {}, || {})
            .await
            .map_err(|error| error.to_string())
    }
}

#[async_trait]
impl<R: Runtime> UpdateFeed for TauriFeed<R> {
    async fn check(&self) -> Result<Option<Box<dyn OfferedUpdate>>, String> {
        use tauri_plugin_updater::UpdaterExt;
        let endpoint = url::Url::parse(&self.settings.endpoint).map_err(|e| e.to_string())?;
        let update = self
            .app
            .updater_builder()
            .pubkey(self.settings.pubkey.clone())
            .endpoints(vec![endpoint])
            .and_then(|builder| builder.header("user-agent", self.user_agent.as_str()))
            .and_then(|builder| builder.build())
            .map_err(|error| error.to_string())?
            .check()
            .await
            .map_err(|error| error.to_string())?;
        Ok(update.map(|update| Box::new(TauriUpdate(update)) as Box<dyn OfferedUpdate>))
    }
}

/// A native message box over the focused window, then a restart that still
/// runs the exit handlers (the Codex process group is stopped first).
pub struct DialogRestartPrompt<R: Runtime> {
    app: AppHandle<R>,
}

impl<R: Runtime> DialogRestartPrompt<R> {
    pub fn new(app: AppHandle<R>) -> Self {
        Self { app }
    }
}

impl<R: Runtime> RestartPrompt for DialogRestartPrompt<R> {
    fn restart_now(&self, version: &str) -> bool {
        use tauri::Manager;
        use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
        let mut dialog = self
            .app
            .dialog()
            .message("Restart Forge to finish the update.")
            .title(format!("Forge {version} is ready to install."))
            .kind(MessageDialogKind::Info)
            .buttons(MessageDialogButtons::OkCancelCustom(
                "Restart".into(),
                "Later".into(),
            ));
        if let Some(window) = self
            .app
            .webview_windows()
            .into_values()
            .find(|window| window.is_focused().unwrap_or(false))
        {
            dialog = dialog.parent(&window);
        }
        dialog.blocking_show()
    }

    fn restart(&self) {
        self.app.request_restart();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::bridge::{BridgeError, ZoomChange};

    #[test]
    fn reads_the_tauri_feed_next_to_the_squirrel_feed() {
        assert_eq!(
            feed_endpoint("https://app.forge.com/api/desktop/updates"),
            "https://app.forge.com/api/desktop/updates/tauri/darwin/{{arch}}/{{current_version}}"
        );
        assert_eq!(compiled_settings(true), Ok(None));
    }

    #[test]
    fn requires_the_update_base_and_public_key_together() {
        let key = test_public_key();
        assert_eq!(origin::validate_updater_settings(None, None), Ok(None));
        assert_eq!(
            origin::validate_updater_settings(Some(" "), Some("")),
            Ok(None)
        );
        assert!(
            origin::validate_updater_settings(Some("https://app.forge.com/api"), None).is_err()
        );
        assert!(origin::validate_updater_settings(None, Some(&key)).is_err());
        assert!(
            origin::validate_updater_settings(Some("http://app.forge.com/api"), Some(&key))
                .is_err()
        );
        assert!(
            origin::validate_updater_settings(Some("https://app.forge.com/api"), Some("not-a-key"))
                .is_err()
        );
        assert_eq!(
            origin::validate_updater_settings(
                Some("https://app.forge.com/api/desktop/updates/"),
                Some(&key)
            ),
            Ok(Some((
                "https://app.forge.com/api/desktop/updates".to_string(),
                key.clone()
            )))
        );
    }

    /// A public key in `tauri signer generate`'s format; no private key exists.
    fn test_public_key() -> String {
        use base64::Engine;
        use base64::engine::general_purpose::STANDARD;
        let mut key = b"Ed".to_vec();
        key.extend([7u8; 40]);
        STANDARD.encode(format!(
            "untrusted comment: minisign public key 0707070707070707\n{}\n",
            STANDARD.encode(key)
        ))
    }

    #[derive(Default)]
    struct Windows {
        events: Mutex<Vec<HostEvent>>,
    }

    impl HostWindows for Windows {
        fn open(&self, _: &str) -> Result<(), BridgeError> {
            Ok(())
        }
        fn navigate(&self, _: &str) -> Result<(), BridgeError> {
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
        fn broadcast(&self, event: &HostEvent) {
            self.events.lock().unwrap().push(event.clone());
        }
        fn broadcast_except(&self, _: &HostEvent, _: &str) {}
        fn send_to_focused(&self, _: &HostEvent) {}
        fn close_focused(&self) {}
        fn reload_focused(&self) {}
        fn zoom_focused(&self, _: ZoomChange) {}
        fn toggle_devtools_focused(&self) {}
        fn focused_url(&self) -> Option<url::Url> {
            None
        }
    }

    struct Offer {
        version: String,
        installs: Arc<AtomicUsize>,
        fail: bool,
    }

    #[async_trait]
    impl OfferedUpdate for Offer {
        fn version(&self) -> String {
            self.version.clone()
        }
        async fn install(&self) -> Result<(), String> {
            if self.fail {
                return Err("signature verification failed".into());
            }
            self.installs.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    /// One scripted feed answer: an offered version and whether installing it fails.
    type Scripted = Result<Option<(&'static str, bool)>, String>;

    /// Answers each check from a script of feed responses.
    struct Feed {
        responses: Mutex<VecDeque<Scripted>>,
        installs: Arc<AtomicUsize>,
        gate: Option<Arc<tokio::sync::Notify>>,
    }

    #[async_trait]
    impl UpdateFeed for Feed {
        async fn check(&self) -> Result<Option<Box<dyn OfferedUpdate>>, String> {
            if let Some(gate) = &self.gate {
                gate.notified().await;
            }
            let response = self.responses.lock().unwrap().pop_front().unwrap();
            Ok(response?.map(|(version, fail)| {
                Box::new(Offer {
                    version: version.into(),
                    installs: Arc::clone(&self.installs),
                    fail,
                }) as Box<dyn OfferedUpdate>
            }))
        }
    }

    struct Prompt {
        answer: bool,
        asked: Mutex<Vec<String>>,
        restarts: AtomicUsize,
    }

    impl RestartPrompt for Prompt {
        fn restart_now(&self, version: &str) -> bool {
            self.asked.lock().unwrap().push(version.into());
            self.answer
        }
        fn restart(&self) {
            self.restarts.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct Fixture {
        service: Arc<UpdateService>,
        windows: Arc<Windows>,
        prompt: Arc<Prompt>,
        installs: Arc<AtomicUsize>,
    }

    fn fixture(
        responses: Vec<Result<Option<(&'static str, bool)>, String>>,
        answer: bool,
        gate: Option<Arc<tokio::sync::Notify>>,
    ) -> Fixture {
        let installs = Arc::new(AtomicUsize::new(0));
        let windows = Arc::new(Windows::default());
        let prompt = Arc::new(Prompt {
            answer,
            asked: Mutex::default(),
            restarts: AtomicUsize::new(0),
        });
        let feed = Arc::new(Feed {
            responses: Mutex::new(responses.into()),
            installs: Arc::clone(&installs),
            gate,
        });
        Fixture {
            service: UpdateService::new(feed, windows.clone(), prompt.clone()),
            windows,
            prompt,
            installs,
        }
    }

    impl Fixture {
        fn events(&self) -> Vec<HostEvent> {
            self.windows.events.lock().unwrap().clone()
        }
    }

    #[tokio::test]
    async fn installs_an_offered_update_announces_it_and_restarts_on_request() {
        let fixture = fixture(vec![Ok(Some(("1.2.4", false)))], true, None);
        assert_eq!(
            fixture.service.check_now().await,
            CheckOutcome::Installed {
                version: "1.2.4".into(),
                restarted: true
            }
        );
        assert_eq!(fixture.installs.load(Ordering::SeqCst), 1);
        assert_eq!(
            fixture.events(),
            vec![HostEvent::UpdateReady {
                version: "1.2.4".into()
            }]
        );
        assert_eq!(*fixture.prompt.asked.lock().unwrap(), vec!["1.2.4"]);
        assert_eq!(fixture.prompt.restarts.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn later_keeps_the_installed_update_for_the_next_launch_without_reinstalling() {
        let fixture = fixture(
            vec![Ok(Some(("1.2.4", false))), Ok(Some(("1.2.4", false)))],
            false,
            None,
        );
        assert_eq!(
            fixture.service.check_now().await,
            CheckOutcome::Installed {
                version: "1.2.4".into(),
                restarted: false
            }
        );
        assert_eq!(
            fixture.service.check_now().await,
            CheckOutcome::AlreadyInstalled("1.2.4".into())
        );
        assert_eq!(fixture.installs.load(Ordering::SeqCst), 1);
        assert_eq!(fixture.events().len(), 1);
        assert_eq!(fixture.prompt.restarts.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn a_paused_release_or_an_unreachable_feed_changes_nothing() {
        let fixture = fixture(
            vec![Ok(None), Err("error sending request".into())],
            true,
            None,
        );
        assert_eq!(fixture.service.check_now().await, CheckOutcome::NotOffered);
        assert_eq!(
            fixture.service.check_now().await,
            CheckOutcome::Failed("error sending request".into())
        );
        assert!(fixture.events().is_empty());
        assert!(fixture.prompt.asked.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_bundle_that_fails_verification_is_not_announced() {
        let fixture = fixture(
            vec![Ok(Some(("1.2.4", true))), Ok(Some(("1.2.3", false)))],
            false,
            None,
        );
        assert!(matches!(
            fixture.service.check_now().await,
            CheckOutcome::Failed(_)
        ));
        assert!(fixture.events().is_empty());
        // A fallback promotion offers an older version; the feed decides.
        assert_eq!(
            fixture.service.check_now().await,
            CheckOutcome::Installed {
                version: "1.2.3".into(),
                restarted: false
            }
        );
    }

    #[tokio::test]
    async fn overlapping_checks_run_once() {
        let gate = Arc::new(tokio::sync::Notify::new());
        let fixture = fixture(vec![Ok(None)], true, Some(gate.clone()));
        let first = {
            let service = Arc::clone(&fixture.service);
            tokio::spawn(async move { service.check_now().await })
        };
        while !fixture.service.state.lock().unwrap().checking {
            tokio::task::yield_now().await;
        }
        assert_eq!(fixture.service.check_now().await, CheckOutcome::Busy);
        gate.notify_one();
        assert_eq!(first.await.unwrap(), CheckOutcome::NotOffered);
    }
}
