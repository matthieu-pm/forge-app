//! Main-frame load failures, ported from the `did-fail-load` handler in
//! `apps/forge/electron/main/window-manager.ts`: when a window cannot load the
//! application origin, a warning offers Retry or Close Window.
//!
//! wry's WebKit navigation delegate implements neither failure callback, so
//! [`webkit`] adds them to its class and re-attaches each window's delegate.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use url::Url;

use crate::navigation::is_app_origin;

/// One failed main-frame navigation, as WebKit reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadFailure {
    pub domain: String,
    pub code: i64,
    pub description: String,
    /// The URL that failed, when WebKit names it.
    pub url: Option<String>,
}

const URL_ERROR_DOMAIN: &str = "NSURLErrorDomain";
const WEBKIT_ERROR_DOMAIN: &str = "WebKitErrorDomain";
/// `NSURLErrorCancelled`: a newer navigation replaced this one.
const URL_ERROR_CANCELLED: i64 = -999;
/// `WebKitErrorFrameLoadInterruptedByPolicyChange`: Forge's navigation policy
/// sent the URL to the browser, or the response became a download.
const WEBKIT_FRAME_LOAD_INTERRUPTED: i64 = 102;
/// `WebKitErrorPlugInWillHandleLoad`.
const WEBKIT_PLUG_IN_WILL_HANDLE_LOAD: i64 = 204;

/// Electron ignores `ERR_ABORTED` (-3); these are WebKit's equivalents.
pub fn is_reportable(failure: &LoadFailure) -> bool {
    !matches!(
        (failure.domain.as_str(), failure.code),
        (URL_ERROR_DOMAIN, URL_ERROR_CANCELLED)
            | (WEBKIT_ERROR_DOMAIN, WEBKIT_FRAME_LOAD_INTERRUPTED)
            | (WEBKIT_ERROR_DOMAIN, WEBKIT_PLUG_IN_WILL_HANDLE_LOAD)
    )
}

/// Electron's `webContents.reload()` loads the failed page again. WebKit keeps
/// the last committed URL after a provisional failure, so Retry loads the
/// failing URL itself when it belongs to the application origin, and reloads
/// otherwise.
pub fn retry_target(failed: Option<&str>, app_origin: &str) -> Option<Url> {
    let url = Url::parse(failed?).ok()?;
    is_app_origin(&url, app_origin).then_some(url)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadFailureChoice {
    Retry,
    CloseWindow,
}

/// Asks what to do about a failed window; blocks until answered.
pub trait LoadFailurePrompt: Send + Sync {
    fn ask(&self, window: &str, description: &str) -> LoadFailureChoice;
}

/// The window whose page failed to load.
pub trait FailedWindow {
    fn exists(&self) -> bool;
    fn retry(&self, failed: Option<&str>);
    fn close(&self);
}

/// Reports each window's failures, one prompt per window at a time.
pub struct LoadFailures {
    prompt: Arc<dyn LoadFailurePrompt>,
    prompting: Mutex<HashSet<String>>,
}

impl LoadFailures {
    pub fn new(prompt: Arc<dyn LoadFailurePrompt>) -> Self {
        Self {
            prompt,
            prompting: Mutex::new(HashSet::new()),
        }
    }

    /// Prompts for `failure` and acts on the answer. Returns the answer, or
    /// `None` when the failure was ignored. Blocks while the prompt is open.
    pub fn handle(
        &self,
        label: &str,
        failure: &LoadFailure,
        window: &dyn FailedWindow,
    ) -> Option<LoadFailureChoice> {
        if !is_reportable(failure) || !window.exists() {
            return None;
        }
        eprintln!(
            "Forge could not load {} in {label}: {} ({} {})",
            failure.url.as_deref().unwrap_or("the page"),
            failure.description,
            failure.domain,
            failure.code
        );
        // A window that keeps failing while its prompt is open needs no second one.
        if !self
            .prompting
            .lock()
            .expect("load failure lock")
            .insert(label.to_string())
        {
            return None;
        }
        let choice = self.prompt.ask(label, &failure.description);
        self.prompting
            .lock()
            .expect("load failure lock")
            .remove(label);
        if !window.exists() {
            return None;
        }
        match choice {
            LoadFailureChoice::Retry => window.retry(failure.url.as_deref()),
            LoadFailureChoice::CloseWindow => window.close(),
        }
        Some(choice)
    }
}

/// Electron's warning box. On macOS `title` was never shown; the message is
/// the alert's bold text and the error description its informative text.
pub struct DialogLoadFailurePrompt<R: tauri::Runtime> {
    app: tauri::AppHandle<R>,
}

impl<R: tauri::Runtime> DialogLoadFailurePrompt<R> {
    pub fn new(app: tauri::AppHandle<R>) -> Self {
        Self { app }
    }
}

impl<R: tauri::Runtime> LoadFailurePrompt for DialogLoadFailurePrompt<R> {
    fn ask(&self, window: &str, description: &str) -> LoadFailureChoice {
        use tauri::Manager;
        use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
        let mut dialog = self
            .app
            .dialog()
            .message(description)
            .title("Forge couldn’t reach the application server.")
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                "Retry".into(),
                "Close Window".into(),
            ));
        if let Some(window) = self.app.get_webview_window(window) {
            dialog = dialog.parent(&window);
        }
        if dialog.blocking_show() {
            LoadFailureChoice::Retry
        } else {
            LoadFailureChoice::CloseWindow
        }
    }
}

/// A Forge window looked up by label each time, so a closed one is noticed.
pub struct TauriFailedWindow<R: tauri::Runtime> {
    pub app: tauri::AppHandle<R>,
    pub label: String,
    pub app_origin: String,
}

impl<R: tauri::Runtime> TauriFailedWindow<R> {
    fn window(&self) -> Option<tauri::WebviewWindow<R>> {
        use tauri::Manager;
        self.app.get_webview_window(&self.label)
    }
}

impl<R: tauri::Runtime> FailedWindow for TauriFailedWindow<R> {
    fn exists(&self) -> bool {
        self.window().is_some()
    }

    fn retry(&self, failed: Option<&str>) {
        let Some(window) = self.window() else {
            return;
        };
        let _ = match retry_target(failed, &self.app_origin) {
            Some(url) => window.navigate(url),
            None => window.reload(),
        };
    }

    fn close(&self) {
        if let Some(window) = self.window() {
            let _ = window.close();
        }
    }
}

/// Receives one window's failures on WebKit's (main) thread.
pub type Observer = Arc<dyn Fn(LoadFailure) + Send + Sync>;

#[cfg(target_os = "macos")]
pub mod webkit {
    use std::ffi::c_void;
    use std::sync::Mutex;

    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    use objc2::{ffi, msg_send, sel};
    use objc2_foundation::{NSError, NSString, NSURL, ns_string};

    use super::{LoadFailure, Observer};

    /// Observers by `WKWebView` address, with their window label.
    static OBSERVERS: Mutex<Vec<(usize, String, Observer)>> = Mutex::new(Vec::new());
    /// Delegate classes by address, and whether both methods were added.
    static INSTALLED: Mutex<Vec<(usize, bool)>> = Mutex::new(Vec::new());

    type DidFail = unsafe extern "C-unwind" fn(
        *mut AnyObject,
        Sel,
        *mut AnyObject,
        *mut AnyObject,
        *mut NSError,
    );

    /// `webView:didFailProvisionalNavigation:withError:` and
    /// `webView:didFailNavigation:withError:`. WebKit sends both for the main
    /// frame only.
    unsafe extern "C-unwind" fn did_fail(
        _delegate: *mut AnyObject,
        _selector: Sel,
        webview: *mut AnyObject,
        _navigation: *mut AnyObject,
        error: *mut NSError,
    ) {
        // SAFETY: WebKit passes a live NSError for the duration of the call.
        let Some(error) = (unsafe { error.as_ref() }) else {
            return;
        };
        let observer = OBSERVERS.lock().ok().and_then(|observers| {
            observers
                .iter()
                .find(|(address, _, _)| *address == webview as usize)
                .map(|(_, _, observer)| observer.clone())
        });
        if let Some(observer) = observer {
            observer(failure_from(error));
        }
    }

    fn failure_from(error: &NSError) -> LoadFailure {
        // WebKit names the failed page with an NSURL; some errors also carry
        // the string form.
        let info = error.userInfo();
        let url = info
            .objectForKey(ns_string!("NSErrorFailingURLStringKey"))
            .and_then(|value| value.downcast::<NSString>().ok())
            .map(|value| value.to_string())
            .or_else(|| {
                info.objectForKey(ns_string!("NSErrorFailingURLKey"))
                    .and_then(|value| value.downcast::<NSURL>().ok())
                    .and_then(|value| value.absoluteString())
                    .map(|value| value.to_string())
            });
        LoadFailure {
            domain: error.domain().to_string(),
            code: error.code() as i64,
            description: error.localizedDescription().to_string(),
            url,
        }
    }

    /// Adds the failure methods to the delegate's class, once per class. The
    /// class is taken from the live delegate because objc2 registers wry's
    /// under a generated, version-specific name. A newer wry that implements
    /// the methods keeps its own, and this reports false.
    fn install(class: &AnyClass) -> bool {
        let address = class as *const AnyClass as usize;
        let mut installed = INSTALLED.lock().expect("install lock");
        if let Some((_, result)) = installed.iter().find(|(known, _)| *known == address) {
            return *result;
        }
        // SAFETY: `did_fail` matches the `v@:@@@` signature registered with it.
        let imp = unsafe { std::mem::transmute::<DidFail, Imp>(did_fail) };
        let mut added = true;
        for selector in [
            sel!(webView:didFailProvisionalNavigation:withError:),
            sel!(webView:didFailNavigation:withError:),
        ] {
            // SAFETY: the class is registered; adding a method is thread-safe.
            let result = unsafe {
                ffi::class_addMethod(
                    class as *const AnyClass as *mut AnyClass,
                    selector,
                    imp,
                    c"v@:@@@".as_ptr(),
                )
            };
            added &= result.as_bool();
        }
        if !added {
            eprintln!(
                "Forge cannot report page load failures: the webview delegate already handles them."
            );
        }
        installed.push((address, added));
        added
    }

    /// Sends the failures of the `WKWebView` at `webview` to `observer`. Call
    /// on the main thread, before the window's first real navigation.
    pub fn observe(webview: *mut c_void, label: &str, observer: Observer) -> bool {
        if webview.is_null() {
            return false;
        }
        let address = webview as usize;
        // SAFETY: `webview` is the live WKWebView Tauri handed to `with_webview`.
        let webview = unsafe { &*(webview as *const AnyObject) };
        // SAFETY: `navigationDelegate` is a WKWebView property getter.
        let delegate: Option<Retained<AnyObject>> =
            unsafe { msg_send![webview, navigationDelegate] };
        let Some(delegate) = delegate else {
            eprintln!(
                "Forge cannot report page load failures: the webview has no navigation delegate."
            );
            return false;
        };
        if !install(delegate.class()) {
            return false;
        }
        OBSERVERS
            .lock()
            .expect("observers lock")
            .push((address, label.to_string(), observer));
        // WebKit records which optional methods a delegate implements when the
        // delegate is set, so set wry's delegate again.
        // SAFETY: the same delegate object, which wry keeps alive.
        let _: () = unsafe { msg_send![webview, setNavigationDelegate: &*delegate] };
        true
    }

    /// Drops the observer of a destroyed window.
    pub fn forget(label: &str) {
        if let Ok(mut observers) = OBSERVERS.lock() {
            observers.retain(|(_, known, _)| known != label);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::OnceLock;

    use super::*;

    const APP_ORIGIN: &str = "https://app.forge.com";

    fn failure(domain: &str, code: i64) -> LoadFailure {
        LoadFailure {
            domain: domain.into(),
            code,
            description: "Could not connect to the server.".into(),
            url: Some("https://app.forge.com/inbox".into()),
        }
    }

    struct Prompt {
        answer: LoadFailureChoice,
        asked: Mutex<Vec<(String, String)>>,
        /// Runs while the prompt is open, to model events during a modal dialog.
        during: OnceLock<Box<dyn Fn() + Send + Sync>>,
    }

    impl Prompt {
        fn new(answer: LoadFailureChoice) -> Arc<Self> {
            Arc::new(Self {
                answer,
                asked: Mutex::new(Vec::new()),
                during: OnceLock::new(),
            })
        }
    }

    impl LoadFailurePrompt for Prompt {
        fn ask(&self, window: &str, description: &str) -> LoadFailureChoice {
            self.asked
                .lock()
                .unwrap()
                .push((window.into(), description.into()));
            if let Some(during) = self.during.get() {
                during();
            }
            self.answer
        }
    }

    #[derive(Default)]
    struct Window {
        gone: std::sync::atomic::AtomicBool,
        actions: Mutex<Vec<String>>,
    }

    impl FailedWindow for Window {
        fn exists(&self) -> bool {
            !self.gone.load(std::sync::atomic::Ordering::SeqCst)
        }
        fn retry(&self, failed: Option<&str>) {
            self.actions
                .lock()
                .unwrap()
                .push(format!("retry {}", failed.unwrap_or("-")));
        }
        fn close(&self) {
            self.actions.lock().unwrap().push("close".into());
        }
    }

    #[test]
    fn ignores_the_webkit_equivalents_of_err_aborted() {
        assert!(!is_reportable(&failure("NSURLErrorDomain", -999)));
        assert!(!is_reportable(&failure("WebKitErrorDomain", 102)));
        assert!(!is_reportable(&failure("WebKitErrorDomain", 204)));
        // Connection refused, timeout, offline, untrusted certificate.
        for code in [-1004, -1001, -1009, -1202] {
            assert!(is_reportable(&failure("NSURLErrorDomain", code)));
        }
        assert!(is_reportable(&failure("WebKitErrorDomain", 101)));
    }

    #[test]
    fn retries_the_failed_page_only_on_the_application_origin() {
        assert_eq!(
            retry_target(Some("https://app.forge.com/inbox?x=1#y"), APP_ORIGIN),
            Some(Url::parse("https://app.forge.com/inbox?x=1#y").unwrap())
        );
        assert_eq!(
            retry_target(Some("https://evil.test/inbox"), APP_ORIGIN),
            None
        );
        assert_eq!(retry_target(Some("not a url"), APP_ORIGIN), None);
        assert_eq!(retry_target(None, APP_ORIGIN), None);
    }

    #[test]
    fn retry_loads_the_failed_page_again_and_close_closes_the_window() {
        let prompt = Prompt::new(LoadFailureChoice::Retry);
        let failures = LoadFailures::new(prompt.clone());
        let window = Window::default();
        let reported = failure("NSURLErrorDomain", -1004);

        assert_eq!(
            failures.handle("forge-1", &reported, &window),
            Some(LoadFailureChoice::Retry)
        );
        assert_eq!(
            *prompt.asked.lock().unwrap(),
            [(
                "forge-1".to_string(),
                "Could not connect to the server.".to_string()
            )]
        );
        assert_eq!(
            *window.actions.lock().unwrap(),
            ["retry https://app.forge.com/inbox"]
        );

        let failures = LoadFailures::new(Prompt::new(LoadFailureChoice::CloseWindow));
        let window = Window::default();
        assert_eq!(
            failures.handle("forge-1", &reported, &window),
            Some(LoadFailureChoice::CloseWindow)
        );
        assert_eq!(*window.actions.lock().unwrap(), ["close"]);
    }

    #[test]
    fn ignored_failures_and_closed_windows_get_no_prompt() {
        let prompt = Prompt::new(LoadFailureChoice::Retry);
        let failures = LoadFailures::new(prompt.clone());
        let window = Window::default();
        assert_eq!(
            failures.handle("forge-1", &failure("NSURLErrorDomain", -999), &window),
            None
        );

        let closed = Window::default();
        closed.gone.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            failures.handle("forge-1", &failure("NSURLErrorDomain", -1004), &closed),
            None
        );
        assert!(prompt.asked.lock().unwrap().is_empty());
        assert!(window.actions.lock().unwrap().is_empty());
    }

    #[test]
    fn does_nothing_when_the_window_closed_while_the_prompt_was_open() {
        let prompt = Prompt::new(LoadFailureChoice::Retry);
        let window = Arc::new(Window::default());
        let closing = Arc::clone(&window);
        let _ = prompt.during.set(Box::new(move || {
            closing
                .gone
                .store(true, std::sync::atomic::Ordering::SeqCst)
        }));
        let failures = LoadFailures::new(prompt.clone());

        assert_eq!(
            failures.handle("forge-1", &failure("NSURLErrorDomain", -1004), &*window),
            None
        );
        assert!(window.actions.lock().unwrap().is_empty());
    }

    #[test]
    fn keeps_one_prompt_per_window_and_prompts_again_after_an_answer() {
        let prompt = Prompt::new(LoadFailureChoice::Retry);
        let failures = Arc::new(LoadFailures::new(prompt.clone()));
        let nested = Arc::new(Mutex::new(Vec::new()));
        {
            let failures = Arc::downgrade(&failures);
            let nested = Arc::clone(&nested);
            let ran = std::sync::atomic::AtomicBool::new(false);
            let _ = prompt.during.set(Box::new(move || {
                // Only one level deep: the other window's prompt runs `during` again.
                if ran.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    return;
                }
                let Some(failures) = failures.upgrade() else {
                    return;
                };
                let window = Window::default();
                let reported = failure("NSURLErrorDomain", -1004);
                let same = failures.handle("forge-1", &reported, &window);
                let other = failures.handle("forge-2", &reported, &window);
                nested.lock().unwrap().extend([same, other]);
            }));
        }
        let window = Window::default();
        let reported = failure("NSURLErrorDomain", -1004);

        assert_eq!(
            failures.handle("forge-1", &reported, &window),
            Some(LoadFailureChoice::Retry)
        );
        assert_eq!(
            *nested.lock().unwrap(),
            [None, Some(LoadFailureChoice::Retry)]
        );
        assert_eq!(
            failures.handle("forge-1", &reported, &window),
            Some(LoadFailureChoice::Retry)
        );
        let asked: Vec<String> = prompt
            .asked
            .lock()
            .unwrap()
            .iter()
            .map(|(window, _)| window.clone())
            .collect();
        assert_eq!(asked, ["forge-1", "forge-2", "forge-1"]);
    }
}
