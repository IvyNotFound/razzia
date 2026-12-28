//! PROTOTYPE jetable : bibliothèque Humble, puis clé vers la page d'activation. Rien de ceci n'entre
//! dans l'application, et rien ne contacte un vrai site : pages inventées, serveur local, fenêtres
//! cachées, clés fausses.
//!
//! cargo run -p razzia-stores --example humble      # parcours complet
//! cargo test -p razzia-stores --example humble     # règles sans fenêtre
#![allow(unsafe_code)]

mod lecteur;
#[cfg(test)]
mod regles;

use lecteur::*;
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, RunEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    test::{mock_context, noop_assets},
    webview::{NewWindowResponse, PermissionResponse},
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
    core::{BOOL, Interface, PWSTR, w},
};

const LIBRARY: &str = "/home/library";
/// Seule action du site permise en arrière-plan : elle remplit la liste.
const LIST_ACTION: &str = "filterUserLibrary";
const WAIT: Duration = Duration::from_secs(8);

pub struct Asked {
    pub method: String,
    pub url: String,
    /// En-tête `Next-Action` : lecture, révélation et paiement partagent la même adresse.
    pub action: Option<String>,
}

#[derive(Clone)]
pub enum Rule {
    /// Fenêtre cachée. Contient l'identifiant de l'action de lecture, relevé dans le code public.
    Read(Option<String>),
    /// Fenêtre où l'utilisateur agit lui-même.
    User,
}

const FORBIDDEN: [&str; 9] = [
    "checkout",
    "cart",
    "payment",
    "payments",
    "billing",
    "membership",
    "subscription",
    "gift",
    "purchases",
];

pub fn allows(rule: &Rule, site: &Url, asked: &Asked) -> bool {
    let Ok(url) = Url::parse(&asked.url) else {
        return false;
    };
    let path = url.path().to_ascii_lowercase();
    let bad = path.contains('%') || path.split('/').any(|p| FORBIDDEN.contains(&p));
    if url.origin() != site.origin() || bad {
        return false;
    }
    match rule {
        Rule::User => true,
        Rule::Read(list) => match asked.method.as_str() {
            "GET" => {
                let file = path.starts_with("/_next/static/") || path == "/robots.txt";
                let query = url.query().unwrap_or_default();
                let page = query
                    .strip_prefix("page=")
                    .is_some_and(|n| n.parse::<u32>().is_ok());
                file || (path == LIBRARY && (query.is_empty() || page))
            }
            "POST" => path == LIBRARY && list.is_some() && asked.action == *list,
            _ => false,
        },
    }
}

/// Pose le filtre. À appeler sur le fil de la fenêtre, avant toute navigation.
fn install(
    webview: &tauri::webview::PlatformWebview,
    allows: impl Fn(&Asked) -> bool + 'static,
    close: impl Fn() + 'static,
) -> windows::core::Result<()> {
    let environment = webview.environment();
    // SAFETY : `with_webview` donne un contrôleur vivant, sur le fil qui l'a créé.
    let core: ICoreWebView2_22 = unsafe { webview.controller().CoreWebView2()? }.cast()?;
    let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
        let done = args.ok_or_else(|| E_POINTER.into()).and_then(|args| {
            // SAFETY : `args` est valide pendant l'appel, sur ce même fil. Chaque emplacement reçoit
            // une chaîne COM, que `take_pwstr` libère une seule fois.
            let asked = unsafe {
                args.Request().and_then(|request| {
                    let (mut method, mut url) = (PWSTR::null(), PWSTR::null());
                    request.Method(&mut method)?;
                    let method = take_pwstr(method);
                    request.Uri(&mut url)?;
                    let url = take_pwstr(url);
                    let headers = request.Headers()?;
                    let mut present = BOOL::default();
                    headers.Contains(w!("Next-Action"), &mut present)?;
                    let action = if present.as_bool() {
                        let mut value = PWSTR::null();
                        headers.GetHeader(w!("Next-Action"), &mut value)?;
                        Some(take_pwstr(value))
                    } else {
                        None
                    };
                    Ok(Asked {
                        method,
                        url,
                        action,
                    })
                })
            };
            if asked.is_ok_and(|asked| allows(&asked)) {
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

/// Toujours cachée : ce prototype ne montre jamais rien.
struct Pane {
    window: WebviewWindow,
    rule: Arc<Mutex<Rule>>,
    site: Url,
}

impl Drop for Pane {
    fn drop(&mut self) {
        let _ = self.window.destroy();
    }
}

impl Pane {
    fn open(app: &AppHandle, rule: Rule, site: &Url, profile: PathBuf) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let label = format!("humble-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        let blank = Url::parse("about:blank").expect("adresse constante");
        let origin = site.origin();
        let window = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(blank))
            .visible(false)
            .focused(false)
            .skip_taskbar(true)
            .data_directory(profile)
            .on_navigation(move |url| url.as_str() == "about:blank" || url.origin() == origin)
            .on_new_window(|_, _| NewWindowResponse::Deny)
            .on_download(|_, _| false)
            .on_permission_request(|_, _| PermissionResponse::Deny)
            .build()
            .expect("fenêtre");
        let rule = Arc::new(Mutex::new(rule));
        let (tx, rx) = mpsc::channel();
        let (held, own, doomed) = (rule.clone(), site.clone(), window.clone());
        window
            .with_webview(move |webview| {
                let check = move |asked: &Asked| allows(&held.lock().expect("règle"), &own, asked);
                let done = install(&webview, check, move || {
                    let _ = doomed.destroy();
                });
                let _ = tx.send(done.is_ok());
            })
            .expect("webview");
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(10)),
            Ok(true),
            "filtre absent"
        );
        Self {
            window,
            rule,
            site: site.clone(),
        }
    }

    /// Corps de fonction. `None` si la page n'a pas répondu.
    fn eval(&self, args: &Value, body: &str) -> Option<Value> {
        let (tx, rx) = mpsc::channel();
        let js = format!("(() => {{ const ARGS = {args};\n{body}\n}})()");
        let sent = self.window.eval_with_callback(js, move |raw| {
            let _ = tx.send(raw);
        });
        sent.ok()?;
        let raw = rx.recv_timeout(Duration::from_secs(5)).ok()?;
        serde_json::from_str::<Value>(&raw)
            .ok()
            .filter(|v| !v.is_null())
    }

    fn goto(&self, path: &str) -> bool {
        let _ = self.eval(&Value::Null, "window.__old = true; return true;");
        let url = self.site.join(path).expect("adresse");
        let end = Instant::now() + WAIT;
        if self.window.navigate(url).is_err() {
            return false;
        }
        let ready = "return window.__old !== true && document.readyState === 'complete';";
        while self.eval(&Value::Null, ready) != Some(json!(true)) {
            if Instant::now() > end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        true
    }
}

/// Relève l'identifiant de l'action de lecture. La page n'est encore que du texte : rien n'y
/// tourne. `None` si le code public ne la nomme plus, ou la nomme deux fois.
fn list_action(pane: &Pane) -> Option<String> {
    if !pane.goto("/robots.txt") {
        return None;
    }
    let js = r#"window.__ids = null; (async () => {
        const html = await (await fetch('/home/library')).text(), ids = new Set();
        for (const src of new Set(html.match(/\/_next\/static\/chunks\/[\w.~-]+\.js/g) ?? [])) {
            const code = await (await fetch(src)).text();
            for (const [, id, name] of code.matchAll(/createServerReference\)\("([0-9a-f]{40,64})",[^)]{0,200}"([A-Za-z]+)"\)/g)) if (name === ARGS) ids.add(id);
        }
        window.__ids = [...ids];
    })().catch(() => { window.__ids = []; }); return true;"#;
    pane.eval(&json!(LIST_ACTION), js)?;
    let end = Instant::now() + WAIT;
    while Instant::now() < end {
        if let Some(ids) = pane.eval(&Value::Null, "return window.__ids;") {
            let ids: Vec<String> = serde_json::from_value(ids).ok()?;
            return <[String; 1]>::try_from(ids).ok().map(|[id]| id);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

fn read_page(pane: &Pane, number: u32) -> Result<(Vec<Row>, u32), Stop> {
    let path = if number == 1 {
        LIBRARY.to_owned()
    } else {
        format!("{LIBRARY}?page={number}")
    };
    if !pane.goto(&path) {
        return Err(Stop::Changed("page non chargée"));
    }
    let end = Instant::now() + WAIT;
    let mut last = None;
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(400));
        let raw = pane.eval(&Value::Null, include_str!("cartes.js"));
        let Some(seen) = raw.and_then(|v| serde_json::from_value::<Seen>(v).ok()) else {
            continue;
        };
        let Some(rows) = page(&seen, number)? else {
            continue;
        };
        // Deux relevés identiques : une liste en cours de remplissage ne passe pas pour complète.
        let now = (rows, seen.pages.iter().copied().max().unwrap_or(1));
        if last.as_ref() == Some(&now) {
            return Ok(now);
        }
        last = Some(now);
    }
    Err(Stop::Changed("liste de la bibliothèque"))
}

fn read_library(app: &AppHandle, site: &Url, profile: PathBuf) -> Result<Vec<Row>, Stop> {
    let pane = Pane::open(app, Rule::Read(None), site, profile);
    let Some(id) = list_action(&pane) else {
        return Err(Stop::Changed("action de lecture"));
    };
    *pane.rule.lock().expect("règle") = Rule::Read(Some(id));
    let (mut rows, pages) = read_page(&pane, 1)?;
    if pages > 20 {
        return Err(Stop::Changed("nombre de pages"));
    }
    for number in 2..=pages {
        let (more, _) = read_page(&pane, number)?;
        // La même page servie deux fois ferait croire à une bibliothèque complète.
        if more.is_empty() || more.iter().any(|r| rows.iter().any(|k| k.id == r.id)) {
            return Err(Stop::Changed("pagination"));
        }
        rows.extend(more);
    }
    Ok(rows)
}

/// Ce que la fiche permet, une fois que l'utilisateur y a révélé la clé.
#[derive(Debug)]
enum Reveal {
    Link(Url),
    Code(Key),
}

fn look(pane: &Pane, row: &Row) -> Option<Reveal> {
    let seen = pane.eval(&Value::Null, include_str!("fiche.js"))?;
    // L'utilisateur a pu naviguer ailleurs : la clé d'un autre jeu ne doit pas être prise.
    if seen["path"] != format!("{LIBRARY}/content/{}", row.id) {
        return None;
    }
    let list = |v: &Value| serde_json::from_value::<Vec<String>>(v.clone()).unwrap_or_default();
    if let Some(url) = direct_link(row.platform, &list(&seen["links"])) {
        return Some(Reveal::Link(url));
    }
    Key::of(row.platform, list(&seen["keys"])).map(Reveal::Code)
}

fn fill(pane: &Pane, platform: Platform, key: &Key) -> String {
    let page = activation(platform).expect("plateforme connue");
    // En vrai, `https://` et l'hôte de la plateforme ; ici, le serveur local.
    let origin = pane.site.origin().ascii_serialization();
    let args =
        json!({ "origin": origin, "path": page.path, "field": page.field, "code": key.expose() });
    let out = pane.eval(&args, include_str!("remplir.js"));
    out.and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

// --- Pages inventées ---

const LIST_ID: &str = "60aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const REVEAL_ID: &str = "70bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const KEY: &str = "AAAAA-BBBBB-CCCCC";

fn id(n: u32) -> String {
    format!("00000000-0000-4000-8000-{n:012}")
}

fn line(n: u32, title: &str, from: &str, icon: &str, note: &str) -> String {
    format!(
        "<div><a href='/home/library/content/{}'><div><div>{icon}<div><div>{title}</div><div>{from}</div></div></div><svg aria-hidden=true></svg></div></a>{note}</div>",
        id(n)
    )
}

/// Le contenu de la liste, tel que le rend l'action de lecture.
fn list(mode: &str, page: u32) -> String {
    let steam = "<svg role=img aria-label=Steam></svg>";
    let next =
        "<nav><a href='/home/library?page=1'>1</a><a href='/home/library?page=2'>2</a></nav>";
    let first = [
        line(
            1,
            "Jeu Inventé Un",
            "Lot Imaginaire",
            steam,
            "<p>Expire le 31 janvier 2027</p>",
        ),
        line(
            2,
            "Jeu Inventé Deux",
            "Choix de Janvier",
            "<svg role=img><title>GOG</title></svg>",
            "",
        ),
        line(
            3,
            "Jeu Inventé Trois",
            "Lot Imaginaire",
            steam,
            "<p>Expire bientôt</p>",
        ),
        line(
            4,
            "Magazine Fictif",
            "Lot Imaginaire",
            "<svg role=img aria-label=Key></svg>",
            "",
        ),
        format!(
            "<div><a href='/home/library/{}'><div>Janvier imaginaire</div></a></div>",
            id(5)
        ),
    ]
    .concat();
    let second = line(
        6,
        "Jeu Inventé Six",
        "Lot Imaginaire",
        "<img alt='Battle.net' src='data:image/gif;base64,R0lGODlhAQABAAAAACw='>",
        "",
    );
    match (mode, page) {
        ("vide", _) => "<h2 id=empty-search-title>Rien</h2>".into(),
        ("deconnecte", _) => "<a href='/self-service/login/browser'>Se connecter</a>".into(),
        ("captcha", _) => {
            "<iframe src='https://newassets.hcaptcha.com/x' width=300 height=300></iframe>".into()
        }
        ("change", _) => "<p>Nouvelle présentation</p>".into(),
        ("etrange", _) => {
            "<div><a href='/home/library/content/pas-un-identifiant'><div>Jeu</div></a></div>"
                .into()
        }
        ("repete", _) => format!("{first}{next}"),
        (_, 2) => format!("{second}{next}"),
        _ => format!("{first}{next}"),
    }
}

/// `POST /home/library` sert à lire comme à révéler : seul l'en-tête les distingue.
fn answer(mode: &str, method: &str, target: &str, action: &str) -> (u16, &'static str, String) {
    let html = "text/html; charset=utf-8";
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let number = query
        .strip_prefix("page=")
        .and_then(|n| n.parse().ok())
        .unwrap_or(1);
    match (method, path) {
        ("GET", "/_next/static/chunks/a.js") => {
            let name = if mode == "sans-action" { "autreAction" } else { LIST_ACTION };
            let code = format!("(0,a.createServerReference)(\"{LIST_ID}\",b.c,void 0,b.f,\"{name}\");(0,a.createServerReference)(\"{REVEAL_ID}\",b.c,void 0,b.f,\"redeemEntitlementAction\")");
            (200, "text/javascript", code)
        }
        ("POST", LIBRARY) if action == LIST_ID => (200, html, list(mode, number)),
        ("GET", LIBRARY) => (200, html, format!(
            "<!doctype html><script src=/_next/static/chunks/a.js></script><main><div id=liste>…</div></main>
             <script>const act = id => fetch(location.href, {{ method: 'POST', headers: {{ 'Next-Action': id }} }});
             act('{REVEAL_ID}'); fetch(location.pathname, {{ method: 'POST' }}); fetch('/membership/home'); navigator.sendBeacon('/home/library', 'x');
             setTimeout(async () => {{ liste.innerHTML = await (await act('{LIST_ID}')).text(); }}, 300);</script>"
        )),
        ("GET", p) if p.starts_with("/home/library/content/") => (200, html, format!(
            "<!doctype html><main><h1>Jeu Inventé Un</h1><p>Référence 12345-ABCDE</p><a href='https://store.steampowered.com/account/registerkey'>Utiliser sur Steam</a>
             <button id=voir onclick=\"window.clics = (window.clics ?? 0) + 1; cle.textContent = '{KEY}'\">Révéler</button><p><span id=cle></span></p></main>"
        )),
        ("GET", "/account/registerkey") => (200, html, "<!doctype html><input id=product_key><input id=accept_ssa type=checkbox><button onclick=\"window.valide = true\">Continuer</button><script>product_key.addEventListener('input', () => { window.vu = product_key.value.length; })</script>".into()),
        ("GET", "/robots.txt") => (200, "text/plain", "x".into()),
        _ => (404, "text/plain", "rien".into()),
    }
}

type Hits = Arc<Mutex<Vec<String>>>;

fn serve(mode: &'static str) -> (Url, Hits) {
    let server = TcpListener::bind("127.0.0.1:0").expect("port local");
    let base = format!("http://{}", server.local_addr().expect("adresse locale"));
    let hits = Hits::default();
    let seen = hits.clone();
    std::thread::spawn(move || {
        for mut stream in server.incoming().flatten() {
            let mut buffer = [0; 16384];
            let n = stream.read(&mut buffer).unwrap_or(0);
            let head = String::from_utf8_lossy(&buffer[..n]).into_owned();
            let mut parts = head.split(' ');
            let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
            // Le navigateur ouvre parfois une connexion d'avance, sans rien demander.
            if method.is_empty() {
                continue;
            }
            let action = head
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("next-action:")
                        .map(|v| v.trim().to_owned())
                })
                .unwrap_or_default();
            seen.lock()
                .expect("journal")
                .push(format!("{method} {target} {action}"));
            let (status, kind, body) = answer(mode, method, target, &action);
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (Url::parse(&base).expect("adresse locale"), hits)
}

fn run(app: &AppHandle) {
    let root = std::env::temp_dir().join(format!("razzia-humble-{}", std::process::id()));

    // 1. Lecture cachée : deux pages, et rien d'autre que la lecture n'atteint le serveur.
    let (site, hits) = serve("normal");
    let rows = read_library(app, &site, root.join("normal")).expect("bibliothèque lisible");
    let day = |d| Expiry::On(chrono::NaiveDate::from_ymd_opt(2027, 1, d).expect("date"));
    let got: Vec<_> = rows
        .iter()
        .map(|r| (r.platform, r.kind, r.expiry, r.bundle))
        .collect();
    assert_eq!(
        got,
        [
            (Platform::Steam, Kind::Game, day(31), false),
            (Platform::Gog, Kind::Game, Expiry::None, false),
            (Platform::Steam, Kind::Game, Expiry::Unreadable, false),
            (Platform::Unknown, Kind::NotGame, Expiry::None, false),
            (Platform::Unknown, Kind::Unsure, Expiry::None, true),
            (Platform::BattleNet, Kind::Game, Expiry::None, false),
        ]
    );
    assert_eq!(
        (rows[0].title.as_str(), rows[0].from.as_deref()),
        ("Jeu Inventé Un", Some("Lot Imaginaire"))
    );
    let sent = hits.lock().expect("journal").clone();
    let posts: Vec<_> = sent.iter().filter(|r| !r.starts_with("GET ")).collect();
    assert_eq!(posts.len(), 2, "{posts:?}");
    assert!(posts.iter().all(|r| r.ends_with(LIST_ID)), "{posts:?}");
    assert!(
        !sent
            .iter()
            .any(|r| r.contains("membership") || r.contains(REVEAL_ID)),
        "{sent:?}"
    );
    println!("lecture : 6 lignes, 2 pages, aucune requête interdite reçue");

    // 2. Chaque refus.
    for (mode, stop) in [
        ("deconnecte", Stop::Disconnected),
        ("captcha", Stop::Captcha),
        ("change", Stop::Changed("liste de la bibliothèque")),
        ("etrange", Stop::Changed("ligne de la bibliothèque")),
        ("repete", Stop::Changed("pagination")),
        ("sans-action", Stop::Changed("action de lecture")),
    ] {
        let (site, _) = serve(mode);
        assert_eq!(
            read_library(app, &site, root.join(mode)),
            Err(stop),
            "{mode}"
        );
        println!("refus : {mode}");
    }
    let (site, _) = serve("vide");
    assert_eq!(read_library(app, &site, root.join("vide")), Ok(vec![]));

    // 3. Fiche, geste de l'utilisateur, puis activation remplie et jamais validée.
    let (site, hits) = serve("normal");
    let sheet = Pane::open(app, Rule::User, &site, root.join("fiche"));
    assert!(sheet.goto(&format!("{LIBRARY}/content/{}", rows[0].id)));
    assert!(look(&sheet, &rows[0]).is_none(), "rien avant la révélation");
    assert_eq!(
        sheet.eval(&Value::Null, "return window.clics ?? 0;"),
        Some(json!(0))
    );
    // Le test joue l'utilisateur. Le prototype n'a aucun moyen de cliquer.
    let _ = sheet.eval(&Value::Null, "voir.click(); return true;");
    assert!(look(&sheet, &rows[2]).is_none(), "clé d'un autre jeu");
    let Some(Reveal::Code(key)) = look(&sheet, &rows[0]) else {
        panic!("clé non lue");
    };
    assert_eq!(format!("{key:?}"), "Key(masquée)");
    let steam = Pane::open(app, Rule::User, &site, root.join("steam"));
    assert!(steam.goto("/robots.txt"));
    assert_eq!(fill(&steam, Platform::Steam, &key), "ailleurs");
    assert!(steam.goto("/account/registerkey"));
    assert_eq!(fill(&steam, Platform::Steam, &key), "rempli");
    let state = "return [product_key.value === ARGS, window.vu, accept_ssa.checked, window.valide === true];";
    assert_eq!(
        steam.eval(&json!(KEY), state),
        Some(json!([true, 17, false, false]))
    );
    let _ = steam.eval(&Value::Null, "product_key.value = 'saisie'; return true;");
    assert_eq!(fill(&steam, Platform::Steam, &key), "champ occupé");
    let sent = hits.lock().expect("journal").clone();
    assert!(
        !sent.iter().any(|r| r.contains(KEY)),
        "clé dans une adresse"
    );
    println!(
        "activation : champ rempli, condition non cochée, rien de validé, clé absente des adresses"
    );

    // Lien direct sur la fiche : préféré à la clé.
    let _ = sheet.eval(
        &Value::Null,
        "document.querySelector('main a').href += '?key=x'; return true;",
    );
    match look(&sheet, &rows[0]) {
        Some(Reveal::Link(url)) => assert_eq!(url.host_str(), Some("store.steampowered.com")),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        owned(&rows[0].title, &[(7, "Jeu inventé un")], &[7]),
        Some(true)
    );

    drop((sheet, steam));
    std::thread::sleep(Duration::from_secs(3));
    let _ = std::fs::remove_dir_all(root);
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let app = app.handle().clone();
            std::thread::spawn(move || {
                let work = std::panic::AssertUnwindSafe(|| run(&app));
                let code = i32::from(std::panic::catch_unwind(work).is_err());
                println!("{}", if code == 0 { "réussi" } else { "ÉCHEC" });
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
