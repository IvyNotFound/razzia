//! PROTOTYPE jetable : les clés Humble Bundle du compte peuvent-elles être lues ? Rien de ceci
//! n'entre dans l'application.
//!
//! cargo run -p razzia-stores --example humble -- <commande> [dossier du profil]
//!
//! - `verifier` : règles du filtre et lecture, sur un serveur local avec de faux secrets.
//! - `connexion <dossier>` : fenêtre VISIBLE. Seulement après l'accord de l'utilisateur.
//! - `essai-connexion <dossier>` : la page de connexion se charge-t-elle ? Fenêtre cachée.
//! - `lire <dossier>` : fenêtre cachée, requêtes GET seulement, une seule lecture.
//!
//! N'affiche que des formes et des nombres. Aucune révélation, aucun choix, aucune activation.
#![allow(unsafe_code)]

use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, Manager, RunEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    test::{mock_context, noop_assets},
    webview::{NewWindowResponse, PageLoadEvent, PermissionResponse},
};
use url::Url;
use webview2_com::{
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        ICoreWebView2_22,
    },
    WebResourceRequestedEventHandler, take_pwstr,
};
use windows::{
    Win32::Foundation::E_POINTER,
    core::{Interface, PWSTR, w},
};

const SHOP: &str = "https://www.humblebundle.com";
const LOGIN: &str = "https://auth.humblebundle.com/self-service/login/browser?return_to=https%3A%2F%2Fwww.humblebundle.com%2Fhome%2Flibrary";
const LIBRARY: &str = "/home/library";
const READ_JS: &str = include_str!("lire.js");
/// Pages lues au plus, et temps entre deux.
const MAX_PAGES: u32 = 25;
const PAUSE_MS: u32 = 4000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// L'utilisateur se connecte lui-même.
    Login,
    /// Tout est caché.
    Read,
}

/// Achat, abonnement, cadeau, réglages du compte.
const FORBIDDEN: [&str; 12] = [
    "checkout",
    "cart",
    "payment",
    "payments",
    "billing",
    "membership",
    "subscription",
    "gift",
    "redeem",
    "settings",
    "wallet",
    "purchases",
];
const PAYERS: [&str; 7] = [
    "paypal.com",
    "stripe.com",
    "braintreegateway.com",
    "braintree-api.com",
    "adyen.com",
    "klarna.com",
    "amazon.com",
];

fn within(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain)
        .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// Tout ce qui n'est pas prévu est refusé. Une révélation, un choix ou un paiement sont des `POST`
/// vers le site : aucun `POST` n'y part, dans aucune phase.
fn allows(phase: Phase, shop: &Url, method: &str, raw: &str) -> bool {
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    if matches!(url.scheme(), "data" | "blob" | "about") {
        return method == "GET";
    }
    let own = url.origin() == shop.origin();
    if url.scheme() != "https" && !own {
        return false;
    }
    // Un chemin encodé cacherait un mot interdit.
    let path = url.path().to_ascii_lowercase();
    if own && path.contains('%') {
        return false;
    }
    let bad = path.split('/').any(|part| FORBIDDEN.contains(&part));
    let get = method == "GET";
    if phase == Phase::Read {
        // `_rsc` : préchargements de la page elle-même, qui multiplieraient les lectures.
        let page = path == LIBRARY || path.starts_with("/home/library/");
        let file = path.starts_with("/_next/static/") || path == "/robots.txt";
        return own && get && !bad && (file || (page && url.query().is_none()));
    }
    let host = url.host_str().unwrap_or_default().trim_end_matches('.');
    if own {
        return !bad && (get || path.starts_with("/cdn-cgi/"));
    }
    if host == "auth.humblebundle.com" {
        let login = [
            "/login",
            "/self-service/login",
            "/self-service/methods/oidc/",
            "/self-service/verification",
            "/cdn-cgi/",
        ];
        return !bad && (get || login.iter().any(|p| path.starts_with(p)));
    }
    if within(host, "humblebundle.com") {
        return get && !bad;
    }
    !PAYERS.iter().any(|payer| within(host, payer))
}

/// Adresse que la fenêtre elle-même peut afficher.
fn may_show(phase: Phase, shop: &Url, url: &Url) -> bool {
    if url.as_str() == "about:blank" {
        return true;
    }
    let providers = ["google.com", "facebook.com", "apple.com"];
    let host = url.host_str().unwrap_or_default();
    let known = url.origin() == shop.origin()
        || within(host, "humblebundle.com")
        || (phase == Phase::Login && providers.iter().any(|p| within(host, p)));
    known && allows(phase, shop, "GET", url.as_str())
}

/// Pose le filtre. À appeler sur le fil de la fenêtre, avant toute navigation.
fn install(
    webview: &tauri::webview::PlatformWebview,
    allows: impl Fn(&str, &str) -> bool + 'static,
    close: impl Fn() + 'static,
) -> windows::core::Result<()> {
    let environment = webview.environment();
    // SAFETY : `with_webview` donne un contrôleur vivant, sur le fil qui l'a créé.
    let core: ICoreWebView2_22 = unsafe { webview.controller().CoreWebView2()? }.cast()?;
    let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
        let done = args.ok_or_else(|| E_POINTER.into()).and_then(|args| {
            // SAFETY : `args` est valide pendant l'appel, sur ce même fil. Les deux emplacements
            // reçoivent des chaînes COM, que `take_pwstr` libère une seule fois.
            let asked = unsafe {
                args.Request().and_then(|request| {
                    let (mut method, mut uri) = (PWSTR::null(), PWSTR::null());
                    request.Method(&mut method)?;
                    let method = take_pwstr(method);
                    request.Uri(&mut uri)?;
                    Ok((method, take_pwstr(uri)))
                })
            };
            if asked.is_ok_and(|(method, uri)| allows(&method, &uri)) {
                return Ok(());
            }
            // SAFETY : objets vivants sur leur fil, textes constants terminés par un zéro.
            unsafe {
                let refusal =
                    environment.CreateWebResourceResponse(None, 403, w!("Bloque"), w!(""))?;
                args.SetResponse(&refusal)
            }
        });
        if done.is_err() {
            close();
        }
        done
    }));
    let mut token = Default::default();
    // SAFETY : objets COM vivants, sur leur fil. WebView2 garde sa référence au gestionnaire.
    unsafe {
        core.add_WebResourceRequested(&handler, &mut token)?;
        core.AddWebResourceRequestedFilterWithRequestSourceKinds(
            w!("*"),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        )
    }
}

struct Flags {
    /// Une page de la bibliothèque a fini de se charger.
    library: AtomicBool,
    closed: AtomicBool,
}

fn open(
    app: &AppHandle,
    phase: Phase,
    shop: &Url,
    profile: PathBuf,
    visible: bool,
) -> Result<(WebviewWindow, Arc<Flags>), &'static str> {
    let flags = Arc::new(Flags {
        library: AtomicBool::new(false),
        closed: AtomicBool::new(false),
    });
    let blank = Url::parse("about:blank").expect("adresse constante");
    let (seen, nav_shop, load_shop) = (flags.clone(), shop.clone(), shop.clone());
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let label = format!("humble-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let popup = (app.clone(), label.clone());
    let window = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(blank))
        .title("razzia (prototype) : Humble Bundle")
        .inner_size(1100.0, 860.0)
        .visible(visible)
        .focused(visible)
        .skip_taskbar(!visible)
        .data_directory(profile)
        .general_autofill_enabled(false)
        .on_navigation(move |url| may_show(phase, &nav_shop, url))
        .on_page_load(move |_, load| {
            let url = load.url();
            if load.event() == PageLoadEvent::Finished
                && url.origin() == load_shop.origin()
                && url.path() == LIBRARY
            {
                seen.library.store(true, Ordering::Relaxed);
            }
        })
        .on_new_window(move |url, _| {
            if phase == Phase::Login {
                let (app, label) = popup.clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(window) = app.get_webview_window(&label) {
                        let _ = window.navigate(url);
                    }
                });
            }
            NewWindowResponse::Deny
        })
        .on_download(|_, _| false)
        .on_permission_request(|_, _| PermissionResponse::Deny)
        .build()
        .map_err(|_| "fenêtre non créée")?;
    let on_close = flags.clone();
    window.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Destroyed) {
            on_close.closed.store(true, Ordering::Relaxed);
        }
    });
    let (tx, rx) = mpsc::channel();
    let (rule_shop, doomed) = (shop.clone(), window.clone());
    let asked = window.with_webview(move |webview| {
        let rule = move |method: &str, url: &str| allows(phase, &rule_shop, method, url);
        let done = install(&webview, rule, move || {
            let _ = doomed.destroy();
        });
        let _ = tx.send(done.is_ok());
    });
    if asked.is_err() || rx.recv_timeout(Duration::from_secs(10)) != Ok(true) {
        let _ = window.destroy();
        return Err("filtre absent, fenêtre fermée");
    }
    Ok((window, flags))
}

fn eval(window: &WebviewWindow, js: &str) -> Value {
    let (tx, rx) = mpsc::channel();
    let sent = window.eval_with_callback(js, move |raw| {
        let _ = tx.send(raw);
    });
    if sent.is_err() {
        return Value::Null;
    }
    rx.recv_timeout(Duration::from_secs(5))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or(Value::Null)
}

fn login(app: &AppHandle, profile: PathBuf) -> Result<String, &'static str> {
    let shop = Url::parse(SHOP).expect("adresse constante");
    let (window, flags) = open(app, Phase::Login, &shop, profile, true)?;
    let page = Url::parse(LOGIN).expect("adresse constante");
    window.navigate(page).map_err(|_| "fenêtre fermée")?;
    let start = Instant::now();
    let out = loop {
        std::thread::sleep(Duration::from_millis(300));
        if flags.closed.load(Ordering::Relaxed) {
            break Err("fermée par l'utilisateur");
        }
        if flags.library.load(Ordering::Relaxed) {
            let _ = window.hide();
            // WebView2 écrit les cookies avec un léger retard.
            std::thread::sleep(Duration::from_secs(6));
            break Ok("retour à la bibliothèque, fenêtre fermée".to_owned());
        }
        if start.elapsed() > Duration::from_secs(20 * 60) {
            break Err("connexion trop longue");
        }
    };
    let _ = window.destroy();
    out
}

/// La page de connexion marche-t-elle sous le filtre ? Fenêtre cachée, rien n'est saisi.
fn probe_login(app: &AppHandle, profile: PathBuf) -> Result<String, &'static str> {
    let shop = Url::parse(SHOP).expect("adresse constante");
    let (window, _) = open(app, Phase::Login, &shop, profile, false)?;
    let page = Url::parse(LOGIN).expect("adresse constante");
    window.navigate(page).map_err(|_| "fenêtre fermée")?;
    std::thread::sleep(Duration::from_secs(10));
    let seen = eval(
        &window,
        "({ hote: location.host, chemin: location.pathname, champs: [...document.querySelectorAll('input:not([type=hidden])')].map(i => i.name + (i.disabled ? ' bloqué' : ' actif')), boutons: [...document.querySelectorAll('button')].map(b => b.innerText.trim().slice(0, 40) + (b.disabled ? ' (bloqué)' : '')) })",
    );
    let _ = window.destroy();
    serde_json::to_string_pretty(&seen).map_err(|_| "résultat illisible")
}

/// Seconde barrière, après celle du script : rien qui ressemble à une donnée du compte ne sort.
fn is_safe(v: &Value) -> bool {
    let fine = |s: &str| {
        let digits = s.bytes().filter(u8::is_ascii_digit).count();
        s.chars().count() <= 60 && !s.contains('@') && digits <= 3 && !s.contains("http")
    };
    match v {
        Value::String(s) => fine(s),
        Value::Array(list) => list.iter().all(is_safe),
        Value::Object(map) => map.iter().all(|(k, v)| fine(k) && is_safe(v)),
        _ => true,
    }
}

fn read(app: &AppHandle, shop: &Url, profile: PathBuf, pause: u32) -> Result<String, &'static str> {
    let (window, flags) = open(app, Phase::Read, shop, profile, false)?;
    let out = read_in(&window, &flags, shop, pause);
    let _ = window.destroy();
    out
}

fn read_in(
    window: &WebviewWindow,
    flags: &Flags,
    shop: &Url,
    pause: u32,
) -> Result<String, &'static str> {
    // Un fichier du site suffit pour avoir son origine : la page elle-même ne s'exécute jamais, et
    // n'envoie donc aucune requête de son propre chef.
    let quiet = shop.join("/robots.txt").expect("adresse constante");
    window.navigate(quiet).map_err(|_| "fenêtre fermée")?;
    let limit = Instant::now() + Duration::from_secs(45);
    let origin = shop.origin().ascii_serialization();
    let here = format!("location.origin === '{origin}' && document.readyState === 'complete'");
    while eval(window, &here) != json!(true) {
        if Instant::now() > limit || flags.closed.load(Ordering::Relaxed) {
            return Err("site inaccessible");
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    let args = json!({ "max": MAX_PAGES, "pause": pause });
    let js = format!(
        "window.__r = null; (async () => {{ const ARGS = {args};\n{READ_JS}\n}})().then(v => {{ window.__r = v; }}, () => {{ window.__r = {{ fin: 'script' }}; }}); true"
    );
    if eval(window, &js) != json!(true) {
        return Err("script non lancé");
    }
    let limit = Instant::now() + Duration::from_secs(300);
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let seen = eval(window, "window.__r");
        if !seen.is_null() {
            return if is_safe(&seen) {
                serde_json::to_string_pretty(&seen).map_err(|_| "résultat illisible")
            } else {
                Err("résultat retenu : une valeur ressemble à une donnée du compte")
            };
        }
        if Instant::now() > limit || flags.closed.load(Ordering::Relaxed) {
            return Err("lecture trop longue");
        }
    }
}

// --- Vérification locale, sans Humble ---

const SECRETS: [&str; 6] = [
    "AAAAA-BBBBB-CCCCC",
    "commandeSecrete",
    "Jeu Tres Prive",
    "quelquun@example.test",
    "jeu_tres_prive_steam",
    "cleidentifiant",
];

fn rules() {
    let shop = Url::parse(SHOP).expect("adresse constante");
    let ok = |phase, method, url: &str| {
        assert!(
            allows(phase, &shop, method, url),
            "{phase:?} {method} {url}"
        );
    };
    let ko = |phase, method, url: &str| {
        assert!(
            !allows(phase, &shop, method, url),
            "{phase:?} {method} {url}"
        );
    };
    ok(
        Phase::Read,
        "GET",
        "https://www.humblebundle.com/home/library",
    );
    ok(
        Phase::Read,
        "GET",
        "https://www.humblebundle.com/home/library/abc",
    );
    ok(
        Phase::Read,
        "GET",
        "https://www.humblebundle.com/_next/static/chunks/a.js",
    );
    for url in [
        "https://www.humblebundle.com/",
        "https://www.humblebundle.com/home/library?_rsc=1",
        "https://www.humblebundle.com/home/purchases",
        "https://www.humblebundle.com/home/%6cibrary/x",
        "https://www.humblebundle.com/membership/home",
        "https://www.humblebundle.com/api/auth/steam/link",
        "https://auth.humblebundle.com/self-service/login",
        "https://autre.test/x",
        "http://www.humblebundle.com/home/library",
        "pas une adresse",
    ] {
        ko(Phase::Read, "GET", url);
    }
    for phase in [Phase::Login, Phase::Read] {
        for method in [
            "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS", "get", "",
        ] {
            for url in [
                "/home/library",
                "/home/library/abc",
                "/membership/home",
                "/",
            ] {
                ko(phase, method, &format!("{SHOP}{url}"));
            }
        }
        for url in [
            "https://www.humblebundle.com/checkout",
            "https://www.humblebundle.com/membership/checkout",
            "https://www.humblebundle.com/gift/x",
            "https://auth.humblebundle.com/self-service/settings/browser",
        ] {
            ko(phase, "GET", url);
            ko(phase, "POST", url);
        }
    }
    let form = "https://auth.humblebundle.com/self-service/login?flow=x";
    ok(Phase::Login, "POST", form);
    ko(Phase::Read, "POST", form);
    ko(Phase::Login, "POST", "https://www.paypal.com/x");
    ko(Phase::Login, "POST", "https://autre.humblebundle.com/x");
    println!("règles du filtre : conformes");
}

/// Page au format du site, avec de faux secrets partout où un vrai compte en aurait.
fn fake(path: &str) -> String {
    let key = |id: &str, shown: Value, at: Value, until: Value| {
        json!({ "id": format!("cleidentifiant{id}"), "title": "Jeu Tres Prive", "type": "steam", "keyIntegrationId": "steam",
            "redemptionData": { "keyFormatted": shown }, "redeemedAt": at, "unavailableAfter": until, "expired": false,
            "redeemable": true, "jeu_tres_prive_steam": "quelquun@example.test" })
    };
    let item = |keys: Value| {
        json!({ "id": "commandeSecrete", "title": "Jeu Tres Prive", "itemType": "Jeu Tres Prive", "type": "bundle",
            "deliveryMethods": ["steam"], "entitlements": { "keys": keys, "downloads": [] } })
    };
    let data = if path == LIBRARY {
        json!({ "items": [item(json!([]))], "total": 1 })
    } else {
        json!({ "userLibraryItem": item(json!([
            key("un", json!("AAAAA-BBBBB-CCCCC"), json!("2026-01-01T00:00:00Z"), Value::Null),
            key("deux", Value::Null, Value::Null, json!("2027-01-01T00:00:00Z")),
        ])) })
    };
    // Une ligne de texte brut précède, comme sur le vrai site.
    let flow = format!("1:T5,é:\n:2:{data}\n");
    let push = json!([1, flow]).to_string().replace('<', "\\u003c");
    format!(
        "<!doctype html><script src=/_next/static/chunks/a.js></script><script>fetch('/espion')</script><script>self.__next_f.push({push})</script>"
    )
}

type Hits = Arc<Mutex<Vec<String>>>;

fn serve() -> (Url, Hits) {
    let server = TcpListener::bind("127.0.0.1:0").expect("port local");
    let base = format!("http://{}", server.local_addr().expect("adresse locale"));
    let hits = Hits::default();
    let seen = hits.clone();
    std::thread::spawn(move || {
        for mut stream in server.incoming().flatten() {
            let mut buffer = [0; 8192];
            let n = stream.read(&mut buffer).unwrap_or(0);
            let head = String::from_utf8_lossy(&buffer[..n]).into_owned();
            let mut parts = head.split(' ');
            let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
            // Le navigateur ouvre parfois une connexion d'avance, sans rien demander.
            if method.is_empty() {
                continue;
            }
            seen.lock()
                .expect("journal")
                .push(format!("{method} {path}"));
            let (status, kind, body) = match path {
                "/_next/static/chunks/a.js" => (200, "text/javascript", "x={id:1,title:1,type:1,deliveryMethods:1,entitlements:1,keys:1,downloads:1,redemptionData:1,keyFormatted:1,redeemedAt:1,unavailableAfter:1,keyIntegrationId:1,steam:1,bundle:1,items:1,total:1};(0,a.createServerReference)(\"00ff\",b.callServer,void 0,b.findSourceMapURL,\"redeemEntitlementAction\")".to_owned()),
                p if p.starts_with(LIBRARY) => (200, "text/html; charset=utf-8", fake(p)),
                _ => (404, "text/plain", "rien".to_owned()),
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (Url::parse(&base).expect("adresse locale"), hits)
}

fn verify(app: &AppHandle) -> Result<String, &'static str> {
    rules();
    let (shop, hits) = serve();
    let root = std::env::temp_dir().join(format!("razzia-humble-{}", std::process::id()));
    let out = read(app, &shop, root.join("lecture"), 50)?;
    println!("{out}");
    for secret in SECRETS {
        assert!(!out.contains(secret), "secret rendu : {secret}");
    }
    let seen: Value = serde_json::from_str(&out).map_err(|_| "sortie illisible")?;
    assert_eq!(seen["fin"], "complet");
    let steam = &seen["boutiques"]["steam / steam"];
    assert_eq!(
        [
            &steam["cles"],
            &steam["revelees"],
            &steam["non_revelees"],
            &steam["avec_expiration"]
        ],
        [2, 1, 1, 1]
    );
    let sent = std::mem::take(&mut *hits.lock().expect("journal"));
    println!("requêtes reçues par le serveur : {sent:?}");
    assert!(
        sent.iter()
            .all(|r| r.starts_with("GET ") && !r.contains("espion"))
    );

    // Les gestes interdits n'atteignent jamais le serveur, depuis la page elle-même.
    let (window, _) = open(app, Phase::Read, &shop, root.join("interdits"), false)?;
    window
        .navigate(shop.join(LIBRARY).expect("adresse locale"))
        .map_err(|_| "fenêtre fermée")?;
    std::thread::sleep(Duration::from_secs(3));
    let tries = "window.__s = []; (async () => { for (const [m, p] of [['POST', '/home/library'], ['POST', '/home/library/x'], ['PUT', '/home/library'], ['DELETE', '/home/library/x'], ['GET', '/membership/checkout'], ['GET', '/home/library?_rsc=1'], ['GET', '/home/library/temoin']]) window.__s.push((await fetch(p, { method: m }).catch(() => ({ status: 0 }))).status); navigator.sendBeacon('/home/library/balise', 'x'); })(); true";
    let _ = eval(&window, tries);
    std::thread::sleep(Duration::from_secs(3));
    let statuses = eval(&window, "window.__s");
    let _ = window.destroy();
    assert_eq!(statuses, json!([403, 403, 403, 403, 403, 403, 200]));
    let sent = hits.lock().expect("journal").clone();
    println!("après les gestes interdits : {sent:?}");
    assert!(sent.contains(&"GET /home/library/temoin".to_owned()));
    assert!(
        sent.iter()
            .all(|r| r.starts_with("GET /home/library") && !r.contains('?')
                || r.contains("chunks/a.js")
                || r.contains("robots.txt"))
    );
    assert!(
        !sent
            .iter()
            .any(|r| r.contains("balise") || r.contains("espion"))
    );
    std::thread::sleep(Duration::from_secs(2));
    let _ = std::fs::remove_dir_all(root);
    Ok("vérification locale réussie".into())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (command, profile) = match args.as_slice() {
        [c] if c == "verifier" => (c.clone(), PathBuf::new()),
        [c, dir] if ["connexion", "essai-connexion", "lire"].contains(&c.as_str()) => {
            (c.clone(), PathBuf::from(dir))
        }
        _ => {
            eprintln!("usage : humble verifier | connexion <dossier> | lire <dossier>");
            std::process::exit(2);
        }
    };
    tauri::Builder::default()
        .setup(move |app| {
            let app = app.handle().clone();
            std::thread::spawn(move || {
                let work = std::panic::AssertUnwindSafe(|| match command.as_str() {
                    "connexion" => login(&app, profile),
                    "essai-connexion" => probe_login(&app, profile),
                    "lire" => {
                        let shop = Url::parse(SHOP).expect("adresse constante");
                        read(&app, &shop, profile, PAUSE_MS)
                    }
                    _ => verify(&app),
                });
                let code = match std::panic::catch_unwind(work) {
                    Ok(Ok(text)) => {
                        println!("{text}");
                        0
                    }
                    Ok(Err(why)) => {
                        println!("arrêt : {why}");
                        1
                    }
                    Err(_) => 1,
                };
                app.exit(code);
            });
            Ok(())
        })
        .build(mock_context(noop_assets()))
        .expect("démarrage de Tauri")
        .run(|_, event| {
            if let RunEvent::ExitRequested {
                api, code: None, ..
            } = event
            {
                api.prevent_exit();
            }
        });
}
