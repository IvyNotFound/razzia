//! La vraie fenêtre WebView2, par Tauri.
//!
//! Aucune capacité n'est accordée à ces fenêtres : Tauri refuse toute commande appelée depuis
//! une origine distante. La navigation, redirections comprises, passe par [`Site::allows`].

use crate::{
    filter,
    tab::{Browser, Page, Site, View},
};
use async_trait::async_trait;
use razzia_contracts::{offer::AccountId, store::StoreError};
use serde_json::Value;
use std::{
    collections::HashSet,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, TryLockError,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};
use tauri::{
    AppHandle, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent, Wry,
    webview::{NewWindowResponse, PageLoadEvent, PermissionResponse},
};
use tokio::{
    sync::{oneshot, watch},
    task::spawn_blocking,
    time::{sleep, timeout},
};
use url::Url;

const LOAD_TIMEOUT: Duration = Duration::from_secs(45);
const FILTER_TIMEOUT: Duration = Duration::from_secs(10);
const EVAL_TIMEOUT: Duration = Duration::from_secs(5);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
/// Les processus de WebView2 gardent le profil ouvert un instant après la fermeture.
const ERASE_TRIES: u32 = 60;
const ERASE_PAUSE: Duration = Duration::from_millis(250);
/// Ceux de wry, sans l'autorisation de lire du son sans geste de l'utilisateur.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection";

/// Une création à la fois. Une fenêtre fille naît sur le fil principal, au milieu de la création
/// d'une autre s'il y en a une en cours : Tauri se bloque alors définitivement.
static CREATING: Mutex<()> = Mutex::new(());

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

/// `<racine>/<boutique>/<compte>`. Le nom du compte ne peut pas sortir du dossier.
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
        Err(StoreError::Internal("identifiant de compte invalide"))
    }
}

/// Google refuse les navigateurs intégrés par une page d'erreur reconnaissable.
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
    /// Navigations refusées, à arrêter aussi quand leur requête se présente.
    refused: Mutex<HashSet<String>>,
    popups: Mutex<Vec<WebviewWindow>>,
}

impl Shared {
    fn allows_request(&self, url: &str) -> bool {
        let refused = self.refused.lock().unwrap_or_else(|e| e.into_inner());
        self.site.allows_request(url) && !refused.contains(url)
    }

    fn close_popups(&self) {
        let popups = std::mem::take(&mut *self.popups.lock().unwrap_or_else(|e| e.into_inner()));
        for popup in popups {
            let _ = popup.destroy();
        }
    }
}

fn builder<'a>(
    app: &'a AppHandle,
    shared: &Arc<Shared>,
    url: Url,
) -> WebviewWindowBuilder<'a, Wry, AppHandle> {
    let site = shared.site;
    let visible = shared.view == View::Visible;
    let label = format!(
        "store-{}-{}",
        site.store.as_str(),
        NEXT_LABEL.fetch_add(1, Ordering::Relaxed)
    );
    let nav = shared.clone();
    WebviewWindowBuilder::new(app, label, WebviewUrl::External(url))
        .title(format!("razzia : {}", site.name))
        .inner_size(1180.0, 860.0)
        .visible(visible)
        .focused(visible)
        .skip_taskbar(!visible)
        .data_directory(shared.profile.clone())
        .additional_browser_args(BROWSER_ARGS)
        .general_autofill_enabled(false)
        // Les tests servent leurs pages par un protocole de l'application, en https.
        .use_https_scheme(cfg!(test))
        .on_navigation(move |url| {
            if is_google_refusal(url) {
                nav.google_refused.store(true, Ordering::Relaxed);
            }
            let ok = url.as_str() == "about:blank" || site.allows(url);
            if !ok {
                let mut refused = nav.refused.lock().unwrap_or_else(|e| e.into_inner());
                refused.insert(url.as_str().to_owned());
                tracing::debug!(
                    store = site.store.as_str(),
                    host = url.host_str(),
                    "navigation bloquée"
                );
            }
            ok
        })
        .on_download(|_, _| false)
        .on_permission_request(|_, _| PermissionResponse::Deny)
}

fn blank() -> Url {
    Url::parse("about:blank").expect("adresse constante")
}

/// Fenêtres encore vivantes en mémoire, pour vérifier que rien ne survit à leur fermeture.
#[cfg(test)]
pub(crate) static ALIVE: Mutex<Vec<(PathBuf, std::sync::Weak<dyn Send + Sync>)>> =
    Mutex::new(Vec::new());

/// Vrai si le filtre est en place. Sans lui, la fenêtre ne doit rien charger.
fn guard_requests(window: &WebviewWindow, shared: &Arc<Shared>) -> bool {
    let (tx, rx) = mpsc::channel();
    let shared = shared.clone();
    #[cfg(test)]
    {
        let probe: Arc<dyn Send + Sync> = shared.clone();
        let entry = (shared.profile.clone(), Arc::downgrade(&probe));
        ALIVE.lock().unwrap_or_else(|e| e.into_inner()).push(entry);
    }
    let asked = window.with_webview(move |webview| {
        let done = filter::install(&webview, move |url| shared.allows_request(url));
        let _ = tx.send(done.is_ok());
    });
    asked.is_ok() && rx.recv_timeout(FILTER_TIMEOUT) == Ok(true)
}

/// La fenêtre s'ouvre vide : le filtre est posé avant la première requête.
///
/// À appeler hors du fil principal : la création attend la boucle d'événements.
fn create(app: &AppHandle, shared: &Arc<Shared>) -> Result<Window, StoreError> {
    let on_load = shared.clone();
    let on_popup = shared.clone();
    let popup_app = app.clone();
    let _creating = CREATING.lock().unwrap_or_else(|e| e.into_inner());
    let window = builder(app, shared, blank())
        .on_page_load(move |_, load| {
            if load.event() == PageLoadEvent::Finished {
                on_load.loads.send_modify(|n| *n += 1);
            }
        })
        .on_new_window(move |url, features| {
            let empty = url.as_str() == "about:blank";
            if on_popup.view == View::Hidden || !(empty || on_popup.site.allows(&url)) {
                return NewWindowResponse::Deny;
            }
            // Occupé : refuser. L'utilisateur pourra cliquer de nouveau.
            let _creating = match CREATING.try_lock() {
                Ok(lock) => lock,
                Err(TryLockError::Poisoned(e)) => e.into_inner(),
                Err(TryLockError::WouldBlock) => return NewWindowResponse::Deny,
            };
            // Fenêtre des connexions tierces : mêmes règles, et aucune autre à partir d'elle.
            let popup = builder(&popup_app, &on_popup, blank())
                .window_features(features)
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .build();
            match popup {
                Ok(window) => {
                    if !guard_requests(&window, &on_popup) {
                        let _ = window.destroy();
                        return NewWindowResponse::Deny;
                    }
                    let mut popups = on_popup.popups.lock().unwrap_or_else(|e| e.into_inner());
                    popups.push(window.clone());
                    NewWindowResponse::Create { window }
                }
                Err(_) => NewWindowResponse::Deny,
            }
        })
        .build()
        .map_err(|_| StoreError::Internal("ouverture de la fenêtre"))?;
    let on_close = shared.clone();
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            on_close.closed.send_replace(true);
            on_close.close_popups();
        }
    });
    let window = Window {
        window,
        shared: shared.clone(),
    };
    if guard_requests(&window.window, shared) {
        Ok(window)
    } else {
        Err(StoreError::Internal("filtre des requêtes absent"))
    }
}

/// Détruit la fenêtre et ses fenêtres filles dans tous les cas, abandon compris.
struct Window {
    window: WebviewWindow,
    shared: Arc<Shared>,
}

impl Drop for Window {
    fn drop(&mut self) {
        self.shared.close_popups();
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
            popups: Mutex::default(),
        });
        let mut loads = shared.loads.subscribe();
        let app = self.app.clone();
        // Si l'appel est abandonné ici, la valeur rendue est détruite, donc la fenêtre aussi.
        let window = spawn_blocking(move || {
            std::fs::create_dir_all(&shared.profile)
                .map_err(|_| StoreError::Internal("dossier du profil"))?;
            create(&app, &shared)
        })
        .await
        .map_err(|_| StoreError::Internal("ouverture de la fenêtre"))??;
        // La page vide du départ ne produit aucun chargement.
        window
            .window
            .navigate(url)
            .map_err(|_| StoreError::Internal("fenêtre fermée"))?;
        if view == View::Hidden {
            let _ = timeout(LOAD_TIMEOUT, loads.wait_for(|n| *n > 0)).await;
        }
        Ok(Box::new(window))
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
        Err(StoreError::Internal("profil encore utilisé, non effacé"))
    }
}

#[async_trait]
impl Page for Window {
    async fn goto(&self, url: Url) -> Result<(), StoreError> {
        if !self.shared.site.allows(&url) {
            return Err(StoreError::Internal("adresse hors de la boutique"));
        }
        let mut loads = self.shared.loads.subscribe();
        let before = *loads.borrow_and_update();
        self.window
            .navigate(url)
            .map_err(|_| StoreError::Internal("fenêtre fermée"))?;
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
        self.shared.close_popups();
        if !*self.shared.closed.borrow() {
            let _ = self.window.destroy();
        }
        let _ = timeout(CLOSE_TIMEOUT, self.closed()).await;
    }
}
