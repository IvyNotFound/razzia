//! The real WebView2 window, through Tauri.
//!
//! No capability is granted to these windows: Tauri refuses any command called from a remote
//! origin. Navigation, redirects included, goes through [`Site::allows`].

use crate::{
    filter,
    tab::{Browser, Page, Site, View, without_fragment},
};
use async_trait::async_trait;
use razzia_contracts::{offer::AccountId, store::StoreError};
use serde_json::Value;
use std::{
    collections::HashSet,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};
use tauri::{
    AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent, Wry,
    webview::{NewWindowResponse, PageLoadEvent, PermissionResponse},
};
use tokio::{
    sync::{oneshot, watch},
    task::spawn_blocking,
    time::{sleep, timeout},
};
use url::Url;

const LOAD_TIMEOUT: Duration = Duration::from_secs(45);
/// On a PC whose processor is saturated, WebView2 takes more than ten seconds to start.
const FILTER_TIMEOUT: Duration = Duration::from_secs(30);
const EVAL_TIMEOUT: Duration = Duration::from_secs(5);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
/// WebView2 processes keep the profile open for a moment after closing.
const ERASE_TRIES: u32 = 60;
const ERASE_PAUSE: Duration = Duration::from_millis(250);
/// Those of wry, minus the permission to play sound without a user gesture.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection";

static NEXT_LABEL: AtomicU64 = AtomicU64::new(0);

pub(crate) struct Webviews {
    app: AppHandle,
    root: PathBuf,
}

impl Webviews {
    pub fn new(app: AppHandle, root: PathBuf) -> Self {
        Self { app, root }
    }
}

/// `<root>/<store>/<account>`. The account name cannot escape the folder.
pub(crate) fn profile_dir(
    root: &Path,
    site: &Site,
    account: &AccountId,
) -> Result<PathBuf, StoreError> {
    let name = &account.0;
    let safe = (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if safe {
        Ok(root.join(site.store.as_str()).join(name))
    } else {
        Err(StoreError::Internal("invalid account identifier"))
    }
}

/// Google refuses embedded browsers with a recognisable error page.
pub(crate) fn is_google_refusal(url: &Url) -> bool {
    url.host_str() == Some("accounts.google.com")
        && (url.path().contains("/rejected")
            || url
                .query()
                .is_some_and(|q| q.contains("disallowed_useragent")))
}

struct Shared {
    site: &'static Site,
    profile: PathBuf,
    view: View,
    loads: watch::Sender<u64>,
    closed: watch::Sender<bool>,
    google_refused: AtomicBool,
    /// Refused navigations, to be stopped again when their request shows up.
    refused: Mutex<HashSet<String>>,
    /// Blocked addresses already logged, each only once.
    told: Mutex<HashSet<String>>,
}

/// Domain and path of an address, for the log. No query, no fragment; a segment that could hold an
/// identifier or a token is masked.
pub(crate) fn place(raw: &str) -> String {
    let Ok(url) = Url::parse(raw) else {
        return "unreadable address".into();
    };
    let hide = |part: &str| {
        let digits = part.bytes().filter(u8::is_ascii_digit).count();
        let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.');
        digits > 4 || part.len() > 30 || !part.bytes().all(plain)
    };
    let path: Vec<&str> = url
        .path()
        .split('/')
        .map(|part| if hide(part) { "*" } else { part })
        .collect();
    let host = url.host_str().unwrap_or("no domain");
    format!("{}://{host}{}", url.scheme(), path.join("/"))
}

impl Shared {
    /// In front of the user, a blocked address may explain a login that fails.
    fn tell(&self, url: &str) {
        if self.view == View::Hidden {
            return;
        }
        let place = place(url);
        let mut told = self.told.lock().unwrap_or_else(|e| e.into_inner());
        if told.insert(place.clone()) {
            tracing::warn!(store = self.site.store.as_str(), "blocked address: {place}");
            #[cfg(test)]
            TOLD.lock().unwrap_or_else(|e| e.into_inner()).push(place);
        }
    }

    fn allows_request(&self, url: &str) -> bool {
        let refused = self.refused.lock().unwrap_or_else(|e| e.into_inner());
        let known = Url::parse(url).is_ok_and(|url| refused.contains(&without_fragment(&url)));
        let ok = self.site.allows_request(url) && !known;
        drop(refused);
        if !ok {
            self.tell(url);
        }
        ok
    }
}

/// What the user sees of a window. Kept apart from its creation so that it can be checked without
/// showing anything.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Look {
    pub visible: bool,
    pub focused: bool,
    pub in_taskbar: bool,
}

impl Look {
    pub fn of(view: View) -> Self {
        let shown = view == View::Visible;
        Self {
            visible: shown,
            focused: shown,
            in_taskbar: shown,
        }
    }
}

fn builder<'a>(
    app: &'a AppHandle,
    shared: &Arc<Shared>,
    label: &str,
) -> WebviewWindowBuilder<'a, Wry, AppHandle> {
    let site = shared.site;
    let look = Look::of(shared.view);
    let nav = shared.clone();
    WebviewWindowBuilder::new(app, label, WebviewUrl::External(blank()))
        .title(format!("razzia: {}", site.name))
        .inner_size(1180.0, 860.0)
        .visible(look.visible)
        .focused(look.focused)
        .skip_taskbar(!look.in_taskbar)
        .data_directory(shared.profile.clone())
        .additional_browser_args(BROWSER_ARGS)
        .general_autofill_enabled(false)
        // Tests serve their pages through an application protocol, over https.
        .use_https_scheme(cfg!(test))
        .on_navigation(move |url| {
            if is_google_refusal(url) {
                nav.google_refused.store(true, Ordering::Relaxed);
            }
            let ok = url.as_str() == "about:blank" || site.allows(url);
            if !ok {
                nav.tell(url.as_str());
                let mut refused = nav.refused.lock().unwrap_or_else(|e| e.into_inner());
                refused.insert(without_fragment(url));
                tracing::debug!(
                    store = site.store.as_str(),
                    host = url.host_str(),
                    "navigation blocked"
                );
            }
            ok
        })
        .on_download(|_, _| false)
        .on_permission_request(|_, _| PermissionResponse::Deny)
}

fn blank() -> Url {
    Url::parse("about:blank").expect("constant address")
}

/// Windows still alive in memory, to check that nothing survives their closing.
#[cfg(test)]
pub(crate) static ALIVE: Mutex<Vec<(PathBuf, std::sync::Weak<dyn Send + Sync>)>> =
    Mutex::new(Vec::new());

/// What the log received.
#[cfg(test)]
pub(crate) static TOLD: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Failures triggered by the tests, per profile.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fault {
    /// The filter cannot be installed.
    Install,
    /// The 403 answer cannot be created.
    Refusal,
}

#[cfg(test)]
pub(crate) static FAULTS: Mutex<std::collections::BTreeMap<PathBuf, Fault>> =
    Mutex::new(std::collections::BTreeMap::new());

/// True if the filter is in place. Without it, the window must not load anything.
fn guard_requests(window: &WebviewWindow, shared: &Arc<Shared>) -> bool {
    let (tx, rx) = mpsc::channel();
    let shared = shared.clone();
    #[cfg(test)]
    {
        let probe: Arc<dyn Send + Sync> = shared.clone();
        let entry = (shared.profile.clone(), Arc::downgrade(&probe));
        ALIVE.lock().unwrap_or_else(|e| e.into_inner()).push(entry);
    }
    #[cfg(test)]
    let fault = FAULTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&shared.profile)
        .copied();
    let doomed = window.clone();
    let asked = window.with_webview(move |webview| {
        #[cfg(test)]
        if fault == Some(Fault::Install) {
            let _ = tx.send(false);
            return;
        }
        let refusal = filter::refusal(&webview);
        #[cfg(test)]
        let refusal = move || match fault {
            Some(Fault::Refusal) => Err(windows::Win32::Foundation::E_FAIL.into()),
            _ => refusal(),
        };
        let allows = move |url: &str| shared.allows_request(url);
        // A refusal that cannot be answered would let the request through: the window closes.
        let done = filter::never_save_passwords(&webview).and_then(|()| {
            filter::install(&webview, allows, refusal, move || {
                let _ = doomed.destroy();
            })
        });
        let _ = tx.send(done.is_ok());
    });
    asked.is_ok() && rx.recv_timeout(FILTER_TIMEOUT) == Ok(true)
}

/// The window opens empty: the filter is in place before the first request.
///
/// Call it off the main thread: creation waits for the event loop.
fn create(app: &AppHandle, shared: &Arc<Shared>) -> Result<Window, StoreError> {
    let on_load = shared.clone();
    let on_popup = shared.clone();
    let popup_app = app.clone();
    let label = format!(
        "store-{}-{}",
        shared.site.store.as_str(),
        NEXT_LABEL.fetch_add(1, Ordering::Relaxed)
    );
    let popup_label = label.clone();
    let window = builder(app, shared, &label)
        .on_page_load(move |_, load| {
            if load.event() == PageLoadEvent::Finished {
                on_load.loads.send_modify(|n| *n += 1);
            }
        })
        .on_new_window(move |url, _| {
            // Never a child window: creating one from this handler can freeze the whole
            // application. The requested page opens in place of this one, off the main thread, if
            // the user is watching. `on_navigation` checks it.
            if on_popup.view != View::Hidden {
                let (app, label) = (popup_app.clone(), popup_label.clone());
                tauri::async_runtime::spawn(async move {
                    if let Some(window) = app.get_webview_window(&label) {
                        let _ = window.navigate(url);
                    }
                });
            }
            NewWindowResponse::Deny
        })
        .build()
        .map_err(|_| StoreError::Internal("opening the window"))?;
    let on_close = shared.clone();
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            on_close.closed.send_replace(true);
        }
    });
    let window = Window {
        window,
        shared: shared.clone(),
    };
    if guard_requests(&window.window, shared) {
        Ok(window)
    } else {
        Err(StoreError::Internal("request filter missing"))
    }
}

/// Destroys the window in every case, abandonment included.
struct Window {
    window: WebviewWindow,
    shared: Arc<Shared>,
}

impl Drop for Window {
    fn drop(&mut self) {
        if !*self.shared.closed.borrow() {
            let _ = self.window.destroy();
        }
    }
}

#[async_trait]
impl Browser for Webviews {
    async fn open(
        &self,
        site: &'static Site,
        account: &AccountId,
        url: Url,
        view: View,
    ) -> Result<Box<dyn Page>, StoreError> {
        let shared = Arc::new(Shared {
            site,
            profile: profile_dir(&self.root, site, account)?,
            view,
            loads: watch::Sender::new(0),
            closed: watch::Sender::new(false),
            google_refused: AtomicBool::new(false),
            refused: Mutex::default(),
            told: Mutex::default(),
        });
        let mut loads = shared.loads.subscribe();
        let app = self.app.clone();
        // If the call is abandoned here, the returned value is dropped, and so is the window.
        let window = spawn_blocking(move || {
            std::fs::create_dir_all(&shared.profile)
                .map_err(|_| StoreError::Internal("profile folder"))?;
            create(&app, &shared)
        })
        .await
        .map_err(|_| StoreError::Internal("opening the window"))??;
        // The initial blank page does not trigger any load.
        window
            .window
            .navigate(url)
            .map_err(|_| StoreError::Internal("window closed"))?;
        if view == View::Hidden {
            let _ = timeout(LOAD_TIMEOUT, loads.wait_for(|n| *n > 0)).await;
        }
        Ok(Box::new(window))
    }

    fn knows(&self, site: &'static Site, account: &AccountId) -> Result<bool, StoreError> {
        profile_dir(&self.root, site, account)?
            .try_exists()
            .map_err(|_| StoreError::Internal("profile folder unreadable"))
    }

    async fn erase(&self, site: &'static Site, account: &AccountId) -> Result<(), StoreError> {
        let dir = profile_dir(&self.root, site, account)?;
        for _ in 0..ERASE_TRIES {
            let target = dir.clone();
            match spawn_blocking(move || std::fs::remove_dir_all(target)).await {
                Ok(Ok(())) => return Ok(()),
                Ok(Err(e)) if e.kind() == ErrorKind::NotFound && !dir.exists() => return Ok(()),
                _ => sleep(ERASE_PAUSE).await,
            }
        }
        Err(StoreError::Internal("profile still in use, not erased"))
    }
}

#[async_trait]
impl Page for Window {
    async fn goto(&self, url: Url) -> Result<(), StoreError> {
        if !self.shared.site.allows(&url) {
            return Err(StoreError::Internal("address outside the store"));
        }
        let mut loads = self.shared.loads.subscribe();
        let before = *loads.borrow_and_update();
        self.window
            .navigate(url)
            .map_err(|_| StoreError::Internal("window closed"))?;
        match timeout(LOAD_TIMEOUT, loads.wait_for(|n| *n > before)).await {
            Ok(Ok(_)) => Ok(()),
            _ => Err(StoreError::Network),
        }
    }

    async fn eval(&self, js: String) -> Value {
        let (tx, rx) = oneshot::channel();
        let tx = Mutex::new(Some(tx));
        let sent = self.window.eval_with_callback(js, move |raw| {
            if let Some(tx) = tx.lock().unwrap_or_else(|e| e.into_inner()).take() {
                let _ = tx.send(raw);
            }
        });
        if sent.is_err() {
            return Value::Null;
        }
        match timeout(EVAL_TIMEOUT, rx).await {
            Ok(Ok(raw)) => serde_json::from_str(&raw).unwrap_or(Value::Null),
            _ => Value::Null,
        }
    }

    async fn closed(&self) {
        let _ = self.shared.closed.subscribe().wait_for(|c| *c).await;
    }

    fn google_refused(&self) -> bool {
        self.shared.google_refused.load(Ordering::Relaxed)
    }

    async fn close(&mut self) {
        if !*self.shared.closed.borrow() {
            let _ = self.window.destroy();
        }
        let _ = timeout(CLOSE_TIMEOUT, self.closed()).await;
    }
}
