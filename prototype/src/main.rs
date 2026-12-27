//! Prototype jetable de l'étape 0. Ne pas réutiliser tel quel.
//!
//! razzia-proto login  <gog|steam|epic>             ouvre la connexion, se ferme une fois connecté
//! razzia-proto check  <gog|steam|epic> [--hidden]  relit la session et la possession
//! razzia-proto dryrun <gog|steam|epic>             décrit le dernier bouton, sans jamais cliquer
//! razzia-proto dryrun <boutique> --url=<page> --js=<fichier>   sonde en lecture seule
//! razzia-proto act <boutique> --url= --js= --marque=<nom>       action réelle, une seule fois
//! razzia-proto idle                                scénario de mesure mémoire
//!
//! Le journal ne contient que des booléens, des compteurs, des hôtes et des libellés de boutons :
//! jamais d'URL complète, de cookie, de jeton ni de nom de compte.

use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, RunEvent, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    tray::TrayIconBuilder,
    webview::{NewWindowResponse, PageLoadEvent},
};

struct Store {
    name: &'static str,
    /// Hôte sur lequel les sondes ont le droit de s'exécuter.
    host: &'static str,
    login_url: &'static str,
    home_url: &'static str,
    offer_url: &'static str,
    /// Domaines autorisés, sous-domaines compris.
    allowed: &'static [&'static str],
    session_js: &'static str,
    offer_js: &'static str,
}

const STORES: [Store; 3] = [
    Store {
        name: "gog",
        host: "www.gog.com",
        login_url: "https://www.gog.com/en##openlogin",
        home_url: "https://www.gog.com/en/",
        offer_url: "https://www.gog.com/en/#giveaway",
        allowed: &[
            "gog.com",
            "accounts.google.com",
            "facebook.com",
            "discord.com",
            "appleid.apple.com",
        ],
        session_js: r#"
            const r = {};
            const u = await (await fetch('/userData.json', {credentials: 'include'})).json();
            r.loggedIn = u.isLoggedIn === true;
            if (r.loggedIn) {
                const g = await fetch('/user/data/games', {credentials: 'include'});
                r.ownedStatus = g.status;
                if (g.ok) {
                    const owned = (await g.json()).owned || [];
                    r.ownedCount = owned.length;
                    r.ownsOffer = owned.includes(1207659803);
                }
            }
            return r;"#,
        offer_js: r#"
            const q = id => document.querySelector(`[selenium-id="${id}"]`);
            const txt = e => e ? e.textContent.replace(/\s+/g, ' ').trim() : null;
            for (let i = 0; i < 20 && !q('giveawayButton') && !q('giveawayHeaderSuccess'); i++) {
                q('giveawaySection')?.scrollIntoView();
                await new Promise(r => setTimeout(r, 500));
            }
            return {
                section: !!q('giveawaySection'),
                lastButton: txt(q('giveawayButton')),
                header: txt(q('giveawayHeader')),
                alreadyClaimed: !!q('giveawayHeaderSuccess'),
                consent: txt(q('giveawayDescription')),
            };"#,
    },
    Store {
        name: "steam",
        host: "store.steampowered.com",
        login_url: "https://store.steampowered.com/login/",
        home_url: "https://store.steampowered.com/",
        // Aucun jeu à conserver le 27/12/2026 : un DLC gratuit sert à observer le parcours.
        offer_url: "https://store.steampowered.com/app/222621/",
        allowed: &["steampowered.com", "steamcommunity.com"],
        session_js: r#"
            const u = await (await fetch('/dynamicstore/userdata/?t=' + Date.now(), {credentials: 'include'})).json();
            return {
                loggedIn: typeof g_AccountID !== 'undefined' && g_AccountID > 0,
                ownedCount: u.rgOwnedApps.length,
                ownedPackages: u.rgOwnedPackages.length,
                ownsOffer: u.rgOwnedApps.includes(222621),
            };"#,
        offer_js: r#"
            const form = document.querySelector('form[action*="addfreelicense"]');
            const box = form?.closest('.game_area_purchase_game_wrapper');
            const txt = s => { const e = box?.querySelector(s); return e ? e.textContent.replace(/\s+/g, ' ').trim() : null; };
            return {
                ageGate: location.pathname.startsWith('/agecheck'),
                alreadyOwned: !!document.querySelector('.game_area_already_owned'),
                freeLicenseForm: !!form,
                subid: form?.querySelector('[name=subid]')?.value ?? null,
                finalPrice: txt('.discount_final_price'),
                keepText: txt('.game_purchase_discount_quantity'),
                lastButton: txt('.btn_addtocart'),
            };"#,
    },
    Store {
        name: "epic",
        host: "store.epicgames.com",
        login_url: "https://www.epicgames.com/id/login?redirectUrl=https%3A%2F%2Fstore.epicgames.com%2Ffr%2F",
        home_url: "https://store.epicgames.com/fr/",
        offer_url: "https://store.epicgames.com/fr/p/monument-valley-3-e8f642",
        allowed: &[
            "epicgames.com",
            "accounts.google.com",
            "facebook.com",
            "appleid.apple.com",
            "live.com",
            "sony.com",
            "accounts.nintendo.com",
            "steamcommunity.com",
        ],
        session_js: r#"
            const nav = document.querySelector('egs-navigation');
            return {
                navFound: !!nav,
                loggedIn: nav?.getAttribute('isloggedin') === 'true',
            };"#,
        // La page produit seulement. « Obtenir » ouvre la commande : pas de clic ici.
        offer_js: r#"
            const label = /^(obtenir|get|acheter|buy now|dans la biblioth|in library|se connecter|bientôt)/i;
            const q = () => [...document.querySelectorAll('aside button, main button')].find(b => label.test(b.textContent.trim()));
            for (let i = 0; i < 20 && !q(); i++) await new Promise(r => setTimeout(r, 500));
            return {
                ctaFound: !!q(),
                ctaText: q()?.textContent.trim() ?? null,
                ctaDisabled: q()?.disabled ?? null,
                alreadyOwned: /biblioth|library/i.test(q()?.textContent ?? ''),
                offers: [...new Set([...document.documentElement.innerHTML.replace(/\\"/g, '"')
                    .matchAll(/"namespace":"([0-9a-f]{32}|[a-z0-9]{3,40})"[^{}]{0,200}"offerId":"([0-9a-f]{32})"|"offerId":"([0-9a-f]{32})"[^{}]{0,200}"namespace":"([0-9a-f]{32}|[a-z0-9]{3,40})"/g)]
                    .map(m => (m[1] || m[4]) + ':' + (m[2] || m[3])))].slice(0, 6),
                prices: [...new Set([...document.querySelectorAll('main span, main strong')].filter(e => !e.children.length)
                    .map(e => e.textContent.trim()).filter(t => /^(-?\d+ ?%|gratuit|free|[\d.,]+\s*€|€\s*[\d.,]+)$/i.test(t)))].slice(0, 8),
            };"#,
    },
];

/// Page de commande Epic. Ne lit que les lignes de total et le bouton final :
/// jamais le moyen de paiement ni l'adresse. Aucun clic.
const EPIC_ORDER_JS: &str = r#"
    const btn = () => [...document.querySelectorAll('button')].find(b => /passer (la )?commande|place order|commander|confirmer/i.test(b.textContent));
    for (let i = 0; i < 30 && !btn(); i++) await new Promise(r => setTimeout(r, 500));
    const lines = document.body.innerText.split('\n').map(s => s.trim()).filter(Boolean);
    const totals = [];
    lines.forEach((l, i) => { if (/^(total|prix|price|sous-total|remise|discount|tva|vat)/i.test(l)) totals.push((l + ' | ' + (lines[i + 1] ?? '')).slice(0, 80)); });
    return {
        path: location.pathname,
        lastButton: btn()?.textContent.trim() ?? null,
        lastButtonDisabled: btn()?.disabled ?? null,
        totals: totals.slice(0, 10),
        buttons: btn() ? undefined : [...document.querySelectorAll('button')].map(b => b.textContent.trim().slice(0, 40)).filter(Boolean).slice(0, 8),
    };"#;

/// Présence d'un défi anti-bot. On le constate, on ne le résout pas.
const CHALLENGE_JS: &str = r#"({
    host: location.host,
    cloudflare: !!document.querySelector('iframe[src*="challenges.cloudflare.com"], #challenge-form, #challenge-running, script[src*="/cdn-cgi/challenge-platform/"]') && document.title.length < 40 && !document.querySelector('main'),
    hcaptcha: !!document.querySelector('iframe[src*="hcaptcha.com"]'),
    recaptcha: !!document.querySelector('iframe[src*="recaptcha"]'),
})"#;

/// Une page de boutique ne doit pas pouvoir appeler une commande de l'application.
const IPC_JS: &str = r#"
    if (!window.__TAURI_INTERNALS__) return {ipc: 'absent'};
    try { await window.__TAURI_INTERNALS__.invoke('ping'); return {ipc: 'ACCESSIBLE'}; }
    catch (e) { return {ipc: 'refusé'}; }"#;

#[tauri::command]
fn ping() -> &'static str {
    "pong"
}

fn data_root() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA absent")).join("razzia-proto")
}

/// La mesure mémoire utilise ses propres profils : partager un profil entre deux
/// instances fausserait l'arbre de processus.
fn profiles_dir() -> PathBuf {
    let idle = std::env::args().nth(1).as_deref() == Some("idle");
    data_root().join(if idle { "profiles-mesure" } else { "profiles" })
}

fn log(kind: &str, data: Value) {
    let line = json!({ "kind": kind, "data": data }).to_string();
    println!("{line}");
    let _ = fs::create_dir_all(data_root());
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(data_root().join("journal.jsonl")) {
        let _ = writeln!(f, "{line}");
    }
}

fn is_allowed(store: &Store, url: &Url) -> bool {
    let host = url.host_str().unwrap_or("");
    // Aucun parcours utile ne passe par le panier ou le paiement de GOG.
    if store.name == "gog" && (url.path().contains("checkout") || url.path().contains("/cart")) {
        return false;
    }
    url.scheme() == "https"
        && store
            .allowed
            .iter()
            .any(|d| host == *d || host.strip_suffix(d).is_some_and(|p| p.ends_with('.')))
}

fn open(app: &AppHandle, store: &'static Store, url: &str, visible: bool) -> WebviewWindow {
    let (tx, rx) = mpsc::channel();
    let window = WebviewWindowBuilder::new(app, store.name, WebviewUrl::External(url.parse().unwrap()))
        .title(format!("razzia prototype : {}", store.name))
        .inner_size(1180.0, 860.0)
        .visible(visible)
        .data_directory(profiles_dir().join(store.name))
        .general_autofill_enabled(false)
        .on_navigation(move |u| {
            let ok = is_allowed(store, u) || u.as_str() == "about:blank";
            if !ok {
                log("navigation_bloquee", json!({ "store": store.name, "host": u.host_str() }));
            }
            ok
        })
        .on_new_window(move |u, _| {
            let ok = is_allowed(store, &u) || u.as_str() == "about:blank";
            log("popup", json!({ "store": store.name, "host": u.host_str(), "autorisee": ok }));
            if ok { NewWindowResponse::Allow } else { NewWindowResponse::Deny }
        })
        .on_page_load(move |_, p| {
            if p.event() == PageLoadEvent::Finished {
                let _ = tx.send(());
            }
        })
        .build()
        .expect("création de la webview");
    let _ = rx.recv_timeout(Duration::from_secs(45));
    window
}

fn eval(window: &WebviewWindow, js: &str) -> Value {
    let (tx, rx) = mpsc::channel();
    let sent = window.eval_with_callback(js, move |s| {
        let _ = tx.send(s);
    });
    if sent.is_err() {
        return Value::Null;
    }
    rx.recv_timeout(Duration::from_secs(5))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(Value::Null)
}

/// WebView2 n'attend pas les promesses : on dépose le résultat puis on le relit.
fn probe(window: &WebviewWindow, body: &str) -> Value {
    let start = format!(
        "window.__rz = null; (async () => {{ {body} }})().then(v => {{ window.__rz = {{ v }} }}, e => {{ window.__rz = {{ err: String(e).slice(0, 160) }} }}); 0"
    );
    eval(window, &start);
    let until = Instant::now() + Duration::from_secs(20);
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(300));
        let r = eval(window, "window.__rz");
        if let Some(v) = r.get("v") {
            return v.clone();
        }
        if r.get("err").is_some() {
            return r;
        }
    }
    json!({ "err": "sans réponse" })
}

fn on_store_host(window: &WebviewWindow, store: &Store) -> bool {
    eval(window, "location.host").as_str() == Some(store.host)
}

fn login(app: &AppHandle, store: &'static Store) {
    let window = open(app, store, store.login_url, true);
    let until = Instant::now() + Duration::from_secs(15 * 60);
    let mut last = Value::Null;
    while Instant::now() < until {
        std::thread::sleep(Duration::from_secs(4));
        if window.is_visible().is_err() {
            log("login", json!({ "store": store.name, "resultat": "fenêtre fermée avant connexion" }));
            return;
        }
        let state = eval(&window, CHALLENGE_JS);
        if state != last {
            log("page", json!({ "store": store.name, "etat": state }));
            last = state;
        }
        if on_store_host(&window, store) {
            let s = probe(&window, store.session_js);
            if s["loggedIn"] == json!(true) {
                log("login", json!({ "store": store.name, "resultat": "connecté", "session": s }));
                let _ = window.set_title(&format!("razzia prototype : {} connecté, fermeture...", store.name));
                std::thread::sleep(Duration::from_secs(6));
                let _ = window.destroy();
                return;
            }
        }
    }
    log("login", json!({ "store": store.name, "resultat": "délai dépassé" }));
    let _ = window.destroy();
}

fn inspect(app: &AppHandle, store: &'static Store, offer: bool, visible: bool) {
    let custom = std::env::args().find_map(|a| a.strip_prefix("--url=").map(str::to_owned));
    let url = custom.as_deref().unwrap_or(if offer { store.offer_url } else { store.home_url });
    let custom_js = std::env::args()
        .find_map(|a| a.strip_prefix("--js=").map(str::to_owned))
        .map(|p| fs::read_to_string(p).expect("--js illisible"));
    let order = url.starts_with("https://store.epicgames.com/purchase?");
    assert!(is_allowed(store, &url.parse().expect("--url invalide")), "--url hors liste");
    let window = open(app, store, url, visible);
    std::thread::sleep(Duration::from_secs(5));
    log("page", json!({ "store": store.name, "visible": visible, "etat": eval(&window, CHALLENGE_JS) }));
    if on_store_host(&window, store) {
        log("ipc", json!({ "store": store.name, "resultat": probe(&window, IPC_JS) }));
        log("session", json!({ "store": store.name, "resultat": probe(&window, store.session_js) }));
        if offer {
            log("simulation", json!({ "store": store.name, "clic": false, "resultat": probe(&window, custom_js.as_deref().unwrap_or(if order { EPIC_ORDER_JS } else { store.offer_js })) }));
            log("page", json!({ "store": store.name, "moment": "fin", "etat": eval(&window, CHALLENGE_JS) }));
        }
    } else {
        log("session", json!({ "store": store.name, "resultat": "hôte inattendu" }));
    }
    let _ = window.destroy();
    std::thread::sleep(Duration::from_secs(2));
}

/// Action réelle, une seule fois par `--marque`. Le marqueur est écrit AVANT l'action :
/// une relance après crash ne peut donc pas la rejouer.
fn act(app: &AppHandle, store: &'static Store) {
    let arg = |name: &str| std::env::args().find_map(|a| a.strip_prefix(name).map(str::to_owned));
    let mark = data_root().join(arg("--marque=").expect("--marque requis"));
    let js = fs::read_to_string(arg("--js=").expect("--js requis")).expect("--js illisible");
    let url = arg("--url=").expect("--url requis");
    assert!(is_allowed(store, &url.parse().expect("--url invalide")), "--url hors liste");
    let window = open(app, store, &url, true);
    std::thread::sleep(Duration::from_secs(4));
    let session = probe(&window, store.session_js);
    if let Some(next) = arg("--puis=") {
        let next: Url = next.parse().expect("--puis invalide");
        assert!(is_allowed(store, &next), "--puis hors liste");
        let path = next.path().to_owned();
        let _ = window.navigate(next);
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(500));
            if eval(&window, "document.readyState + location.pathname").as_str() == Some(&format!("complete{path}")) {
                break;
            }
        }
    }
    if !on_store_host(&window, store) || session["loggedIn"] != json!(true) {
        log("action", json!({ "store": store.name, "resultat": "non connecté, abandon" }));
    } else if OpenOptions::new().write(true).create_new(true).open(&mark).is_err() {
        log("action", json!({ "store": store.name, "resultat": "déjà tentée, abandon" }));
    } else {
        let result = probe(&window, &js);
        let unfinished = result["aFinir"] == json!(true) || result.get("err").is_some();
        log("action", json!({ "store": store.name, "resultat": result }));
        std::thread::sleep(Duration::from_secs(5));
        if unfinished {
            // L'utilisateur termine lui-même, puis ferme la fenêtre.
            let _ = window.set_title("razzia prototype : à toi de terminer, puis ferme cette fenêtre");
            let _ = window.set_focus();
            let until = Instant::now() + Duration::from_secs(5 * 60);
            while Instant::now() < until && window.is_visible().is_ok() {
                std::thread::sleep(Duration::from_secs(1));
            }
            log("action", json!({ "store": store.name, "resultat": "fenêtre rendue par l'utilisateur ou délai dépassé" }));
        }
    }
    let _ = window.destroy();
    std::thread::sleep(Duration::from_secs(2));
}

fn idle(app: &AppHandle) {
    let stage = |name: &str, secs: u64| {
        log("etape", json!(name));
        std::thread::sleep(Duration::from_secs(secs));
    };
    stage("1_demarrage_sans_webview", 15);
    let windows: Vec<_> = STORES.iter().map(|s| open(app, s, s.home_url, false)).collect();
    stage("2_trois_boutiques_ouvertes", 15);
    windows.iter().for_each(|w| {
        let _ = w.destroy();
    });
    drop(windows);
    stage("3_boutiques_detruites", 40);
    for run in ["froid", "tiede"] {
        let (tx, rx) = mpsc::channel();
        let t = Instant::now();
        let w = WebviewWindowBuilder::new(app, "ui", WebviewUrl::App("index.html".into()))
            .title("razzia")
            .on_page_load(move |_, p| {
                if p.event() == PageLoadEvent::Finished {
                    let _ = tx.send(());
                }
            })
            .build()
            .expect("fenêtre locale");
        let _ = rx.recv_timeout(Duration::from_secs(10));
        log("ouverture_ui_ms", json!({ "essai": run, "ms": t.elapsed().as_millis() as u64 }));
        std::thread::sleep(Duration::from_secs(3));
        let _ = w.destroy();
        std::thread::sleep(Duration::from_secs(if run == "froid" { 1 } else { 15 }));
    }
    stage("4_fenetre_detruite", 75);
    log("etape", json!("5_fin"));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().cloned().unwrap_or_default();
    let store = args.get(1).and_then(|n| STORES.iter().find(|s| s.name == n));
    let hidden = args.iter().any(|a| a == "--hidden");
    if !matches!((mode.as_str(), store), ("login" | "check" | "dryrun" | "act", Some(_)) | ("idle", _)) {
        eprintln!("usage : razzia-proto login|check|dryrun <gog|steam|epic> [--hidden] | idle");
        std::process::exit(2);
    }

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![ping])
        .setup(move |app| {
            TrayIconBuilder::new()
                .icon(app.default_window_icon().expect("icône").clone())
                .tooltip("razzia (prototype)")
                .build(app)?;
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                match (mode.as_str(), store) {
                    ("login", Some(s)) => login(&handle, s),
                    ("check", Some(s)) => inspect(&handle, s, false, !hidden),
                    ("dryrun", Some(s)) => inspect(&handle, s, true, !hidden),
                    ("act", Some(s)) => act(&handle, s),
                    _ => idle(&handle),
                }
                handle.exit(0);
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("démarrage de Tauri")
        .run(|_, event| {
            // La dernière fenêtre fermée ne doit pas arrêter l'application.
            if let RunEvent::ExitRequested { api, code: None, .. } = event {
                api.prevent_exit();
            }
        });
}
