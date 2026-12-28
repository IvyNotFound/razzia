//! Parcourt la vraie interface dans WebView2, sous la CSP livrée, avec `FakeApi`.
//! Fenêtre cachée : `cargo test` n'affiche jamais rien.

use crate::{
    isolation::{eval, with_app},
    win32::frame,
    window::{self, LABEL},
};
use razzia_contracts::api::{AppApi, AppSnapshot, Notice, SNAPSHOT_EVENT, Settings, Shell};
use razzia_fakes::{FakeApi, scenario::Scenario};
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

/// L'événement `snapshot` seulement : ni notification ni démarrage automatique.
#[derive(Default)]
struct EventsOnly(OnceLock<AppHandle>);

impl Shell for EventsOnly {
    fn snapshot_changed(&self, snapshot: &AppSnapshot) {
        if let Some(app) = self.0.get() {
            app.emit_to(LABEL, SNAPSHOT_EVENT, snapshot).unwrap();
        }
    }
    fn notify(&self, _: Notice) {}
    fn set_autostart(&self, _: bool) {}
}

/// Tout ce qui ne doit jamais arriver : page bloquée par la CSP, exception, promesse rejetée.
const WATCH: &str = "window.__bad = [];
    addEventListener('securitypolicyviolation', e => __bad.push('CSP ' + e.violatedDirective + ' ' + e.blockedURI));
    addEventListener('error', e => __bad.push('erreur ' + e.message));
    addEventListener('unhandledrejection', e => __bad.push('promesse ' + e.reason));";

struct Page(WebviewWindow);

impl Page {
    fn open(app: &AppHandle, profile: &Path) -> Self {
        // La même que la vraie, cachée.
        let window = window::local(app, "index.html".into())
            .visible(false)
            .focused(false)
            .data_directory(profile.to_owned())
            .initialization_script(WATCH)
            .build()
            .unwrap();
        let page = Self(window);
        frame::paint_border(page.0.hwnd().unwrap()).unwrap();
        frame::watch_bar(&page.0).unwrap();
        page.until("premier écran", "!!document.querySelector('main h1')");
        page
    }

    fn js(&self, js: &str) -> Value {
        eval(&self.0, js)
    }

    fn until(&self, what: &str, condition: &str) {
        let end = Instant::now() + Duration::from_secs(30);
        while self.js(condition) != json!(true) {
            assert!(Instant::now() < end, "délai dépassé : {what}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Titre présent, images chargées, rien de bloqué ni d'échoué.
    fn check(&self, name: &str) {
        let loaded = "[...document.images].every(i => i.complete)";
        self.until(&format!("{name}, images"), loaded);
        let state = self.js(
            "({ title: document.querySelector('main h1')?.textContent.trim() ?? '',
                text: document.body.textContent.length,
                styled: getComputedStyle(document.body).margin === '0px',
                broken: [...document.images].filter(i => !i.naturalWidth).map(i => i.src),
                bad: window.__bad })",
        );
        println!("{name} : {}", state["title"]);
        assert_ne!(state["title"], json!(""), "{name} : {state}");
        assert!(state["text"].as_u64().unwrap() > 40, "{name} : {state}");
        assert_eq!(state["styled"], json!(true), "{name} : {state}");
        assert_eq!(state["broken"], json!([]), "{name}");
        assert_eq!(state["bad"], json!([]), "{name}");
    }

    /// Le même appel que l'interface. Rend « ok » ou le code d'erreur.
    fn invoke(&self, command: &str, args: Value) -> Value {
        self.js(&format!(
            "window.__answer = null; __TAURI_INTERNALS__.invoke('{command}', {args})
                .then(() => {{ __answer = 'ok' }}, e => {{ __answer = String(e) }}); 0"
        ));
        self.until(command, "window.__answer !== null");
        self.js("window.__answer")
    }
}

fn french(snapshot: &AppSnapshot) -> Settings {
    Settings {
        language: Some("fr".into()),
        ..snapshot.settings.clone()
    }
}

fn visit(scenario: Scenario, walk: impl FnOnce(Page) + Send + 'static) {
    let shell = Arc::new(EventsOnly::default());
    let api: Arc<dyn AppApi> = Arc::new(FakeApi::new(scenario, Some(shell.clone())));
    // Les titres attendus sont en français, quelle que soit la langue de la machine.
    let settings = french(&scenario.snapshot(Default::default()));
    tauri::async_runtime::block_on(api.save_settings(settings)).unwrap();
    with_app(api, move |app, profile| {
        let _ = shell.0.set(app.clone());
        walk(Page::open(app, profile));
    });
}

#[test]
fn every_screen_works_in_webview2() {
    for (name, scenario) in Scenario::ALL {
        match scenario {
            Scenario::Onboarding => visit(scenario, walk_tutorial),
            Scenario::Active => visit(scenario, walk_active),
            _ => visit(scenario, move |page| page.check(name)),
        }
    }
}

fn walk_tutorial(page: Page) {
    for step in 1..=7 {
        page.until(
            "étape du tutoriel",
            &format!("document.querySelector('header p').textContent.trim() === '{step} sur 7'"),
        );
        page.check(&format!("tutoriel {step}"));
        // « Plus tard » plutôt que « Se connecter ».
        page.js("(document.querySelector('.buttons .quiet') ?? document.querySelector('.buttons .go')).click(); 0");
    }
    page.until("fin du tutoriel", "!document.querySelector('.tour')");
    page.check("accueil après le tutoriel");
}

fn walk_active(page: Page) {
    page.check("accueil");
    let snapshot = Scenario::Active.snapshot(Default::default());
    let settings = french(&snapshot);
    // Mêmes adresses que les notifications.
    for (hash, title) in [
        ("#/historique", "économisés"),
        ("#/comptes", "Comptes"),
        ("#/reglages", "Réglages"),
        ("#/accueil", "Accueil"),
    ] {
        page.js(&format!("location.hash = '{hash}'; 0"));
        page.until(
            hash,
            &format!("!!document.querySelector('main h1')?.textContent.includes('{title}')"),
        );
        page.check(hash);
    }

    // L'interface n'a pas fait cet appel : si l'écran change, l'événement est bien arrivé.
    let paused = "document.body.textContent.includes('En pause')";
    assert_eq!(page.js(paused), json!(false));
    assert_eq!(page.invoke("set_paused", json!({ "paused": true })), "ok");
    page.until("événement snapshot", paused);
    page.invoke("set_paused", json!({ "paused": false }));

    let steam = snapshot
        .current
        .iter()
        .find(|o| o.store.as_str() == "steam")
        .unwrap();
    for (command, args, answer) in [
        ("get_snapshot", json!({}), "ok"),
        ("get_history", json!({}), "ok"),
        ("check_now", json!({}), "ok"),
        ("logout", json!({ "store": "epic" }), "ok"),
        ("login", json!({ "store": "epic" }), "ok"),
        ("save_settings", json!({ "settings": settings }), "ok"),
        (
            "open_offer",
            json!({ "offer": snapshot.current[0].id }),
            "ok",
        ),
        ("mark_owned", json!({ "offer": steam.id }), "ok"),
        (
            "open_offer",
            json!({ "offer": "epic:inconnue" }),
            "unknown_offer",
        ),
    ] {
        assert_eq!(page.invoke(command, args), answer, "{command}");
    }
    page.check("accueil après les commandes");

    // Sans l'afficher : réduire ou agrandir ne se vérifie qu'en CI (`essai-fenetre.ps1`).
    let bar = page.js("[...document.querySelectorAll('.bar button')].map(b => b.ariaLabel)");
    assert_eq!(bar, json!(["Réduire", "Agrandir", "Fermer"]));
    assert_eq!(
        page.invoke("plugin:window|is_maximized", json!({ "label": LABEL })),
        "ok"
    );

    page.js("fetch('https://example.com').catch(() => {}); 0");
    page.until("blocage par la CSP", "window.__bad.length > 0");
    let blocked = page.js("window.__bad[0]");
    assert!(
        blocked.as_str().unwrap().starts_with("CSP connect-src"),
        "{blocked}"
    );

    // Le bouton de l'interface détruit la fenêtre, pas l'application.
    let app = page.0.app_handle().clone();
    page.js("document.querySelector('.bar button:last-child').click(); 0");
    let end = Instant::now() + Duration::from_secs(10);
    while app.get_webview_window(LABEL).is_some() {
        assert!(Instant::now() < end, "fenêtre encore là après « Fermer »");
        std::thread::sleep(Duration::from_millis(20));
    }
}
