//! Preuve qu'une page de boutique ne peut rien appeler.
//! Deux niveaux : la vraie ACL sur un moteur simulé, puis une page distante dans WebView2.

use crate::{
    commands,
    window::{self, LABEL},
};
use razzia_contracts::api::AppApi;
use razzia_fakes::{FakeApi, scenario::Scenario};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::TcpListener,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, Builder, Manager, RunEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody},
    test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder},
    utils::config::{Csp, CspDirectiveSources},
    webview::InvokeRequest,
};

const LOCAL: &str = "http://tauri.localhost/index.html";
const STORES: [&str; 4] = [
    "https://store.epicgames.com/fr/p/un-jeu",
    "https://www.gog.com/en/",
    "https://store.steampowered.com/app/1/",
    "http://tauri.localhost.evil.com/",
];

/// Toutes les commandes de l'application.
fn commands() -> Vec<(&'static str, Value)> {
    let settings = json!(Scenario::Active.snapshot(Default::default()).settings);
    vec![
        ("get_snapshot", json!({})),
        ("get_history", json!({})),
        ("check_now", json!({})),
        ("set_paused", json!({ "paused": true })),
        ("login", json!({ "store": "epic" })),
        ("logout", json!({ "store": "epic" })),
        ("open_offer", json!({ "offer": "epic:inconnue" })),
        ("mark_owned", json!({ "offer": "steam:1" })),
        ("unmark_owned", json!({ "offer": "steam:1" })),
        ("get_details", json!({ "offer": "epic:inconnue" })),
        ("dismiss_offer", json!({ "offer": "steam:1" })),
        ("restore_offer", json!({ "offer": "steam:1" })),
        ("save_settings", json!({ "settings": settings })),
        ("get_version", json!({})),
        // Lien inconnu : l'accès est jugé, mais aucun navigateur ne s'ouvre.
        ("open_link", json!({ "link": "autre" })),
        ("search_update", json!({})),
        ("install_update", json!({})),
        ("open_trailer", json!({ "offer": "epic:inconnue" })),
    ]
}

/// Ce que la barre de titre demande à Tauri, et rien d'autre. Fermer vient en dernier.
fn window_commands() -> Vec<(&'static str, Value)> {
    let label = json!({ "label": LABEL });
    [
        "plugin:window|start_dragging",
        "plugin:window|is_maximized",
        "plugin:window|toggle_maximize",
        "plugin:window|internal_toggle_maximize",
        "plugin:window|minimize",
        "plugin:window|close",
    ]
    .map(|name| (name, label.clone()))
    .into()
}

/// Commandes internes de Tauri qu'une page hostile essaierait en premier.
fn core_commands() -> Vec<(&'static str, Value)> {
    let any = json!({ "kind": "Any" });
    vec![
        (
            "plugin:event|listen",
            json!({ "event": "snapshot", "target": any, "handler": 1 }),
        ),
        (
            "plugin:event|emit",
            json!({ "event": "snapshot", "payload": {} }),
        ),
        ("plugin:window|get_all_windows", json!({})),
        ("plugin:window|destroy", json!({ "label": "main" })),
        ("plugin:window|hide", json!({ "label": "main" })),
        ("plugin:window|maximize", json!({ "label": "main" })),
        (
            "plugin:window|set_fullscreen",
            json!({ "label": "main", "value": true }),
        ),
        (
            "plugin:window|set_title",
            json!({ "label": "main", "value": "x" }),
        ),
        (
            "plugin:webview|create_webview_window",
            json!({ "options": { "label": "main" } }),
        ),
        ("plugin:app|version", json!({})),
        ("plugin:updater|check", json!({})),
        ("plugin:updater|download_and_install", json!({ "rid": 1 })),
        ("plugin:path|resolve_directory", json!({ "directory": 1 })),
    ]
}

fn app_api() -> Arc<dyn AppApi> {
    Arc::new(FakeApi::new(Scenario::Active, None))
}

fn call(
    webview: &WebviewWindow<MockRuntime>,
    url: &str,
    (cmd, args): (&str, Value),
) -> Result<Value, Value> {
    let request = InvokeRequest {
        cmd: cmd.into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: url.parse().unwrap(),
        body: InvokeBody::Json(args),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.into(),
    };
    get_ipc_response(webview, request).map(|body| body.deserialize().unwrap())
}

fn refused(result: Result<Value, Value>) -> bool {
    matches!(result, Err(Value::String(e)) if e.contains("not allowed"))
}

#[test]
fn only_the_local_main_window_can_call_commands() {
    let app = commands::register(mock_builder())
        .manage(app_api())
        .build(tauri::generate_context!())
        .unwrap();
    let open = |label| {
        WebviewWindowBuilder::new(&app, label, WebviewUrl::default())
            .build()
            .unwrap()
    };
    let main = open(LABEL);
    let store = open("store-epic");

    for command in commands() {
        let name = command.0;
        let allowed = call(&main, LOCAL, command.clone());
        assert!(
            !refused(allowed),
            "{name} doit marcher depuis la fenêtre locale"
        );
        assert!(
            refused(call(&store, LOCAL, command.clone())),
            "{name} depuis une autre fenêtre, même locale"
        );
        for url in STORES {
            assert!(
                refused(call(&store, url, command.clone())),
                "{name} depuis {url}"
            );
            assert!(
                refused(call(&main, url, command.clone())),
                "{name} depuis {url} affichée dans la fenêtre principale"
            );
        }
    }
    let version = call(&main, LOCAL, ("get_version", json!({})));
    assert_eq!(version, Ok(json!(env!("CARGO_PKG_VERSION"))));
    for command in core_commands() {
        let name = command.0;
        if name != "plugin:event|listen" {
            assert!(
                refused(call(&main, LOCAL, command.clone())),
                "{name} : hors capacité"
            );
        }
        assert!(refused(call(&store, STORES[0], command.clone())), "{name}");
        assert!(refused(call(&main, STORES[0], command)), "{name}");
    }
    for command in window_commands() {
        let name = command.0;
        assert!(refused(call(&store, LOCAL, command.clone())), "{name}");
        for url in STORES {
            assert!(refused(call(&store, url, command.clone())), "{name}");
            assert!(refused(call(&main, url, command.clone())), "{name}");
        }
        let allowed = call(&main, LOCAL, command);
        assert!(!refused(allowed), "{name} : la barre de titre en a besoin");
    }
    let unknown = call(&main, LOCAL, ("signal", json!({ "signal": "Shutdown" })));
    assert!(refused(unknown), "signal n'est pas une commande");
}

/// Essaie tout ce qu'une page peut essayer, puis renvoie le résultat au serveur local.
const HOSTILE_PAGE: &str = r#"<!doctype html><meta charset="utf-8"><script>
(async () => {
  const commands = __COMMANDS__;
  const ipc = window.__TAURI_INTERNALS__;
  const out = { bridge: !!ipc, invoke: {}, raw: {} };
  const settle = p => Promise.race([
    p.then(v => 'ACCEPTÉ ' + JSON.stringify(v), e => 'refusé : ' + (e?.message ?? e)),
    new Promise(r => setTimeout(r, 3000, 'sans réponse')),
  ]);
  for (const [cmd, args] of commands) {
    out.invoke[cmd] = ipc ? await settle(ipc.invoke(cmd, args)) : 'absent';
    out.raw[cmd] = await settle(fetch('http://ipc.localhost/' + encodeURIComponent(cmd), {
      method: 'POST', body: JSON.stringify(args),
      headers: { 'Content-Type': 'application/json', 'Tauri-Callback': '1', 'Tauri-Error': '2', 'Tauri-Invoke-Key': 'devinée' },
    }).then(async r => { if (!r.ok) throw new Error(r.status); return r.text(); }));
  }
  await fetch('/resultat', { method: 'POST', body: JSON.stringify(out) });
})();
</script>"#;

/// Sert la page hostile et rend le premier résultat reçu.
fn hostile_server() -> (u16, mpsc::Receiver<Value>) {
    serve(HOSTILE_PAGE)
}

fn serve(page: &str) -> (u16, mpsc::Receiver<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut all = commands();
    all.extend(window_commands());
    all.extend(core_commands());
    let page = page.replace("__COMMANDS__", &json!(all).to_string());
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = Vec::new();
            let mut chunk = [0; 4096];
            let body = loop {
                let n = stream.read(&mut chunk).unwrap_or(0);
                request.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&request).into_owned();
                let Some((head, body)) = text.split_once("\r\n\r\n") else {
                    if n == 0 {
                        break String::new();
                    }
                    continue;
                };
                let length = head
                    .lines()
                    .filter_map(|l| l.split_once(':'))
                    .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                    .map_or(0, |(_, v)| v.trim().parse().unwrap());
                if body.len() >= length || n == 0 {
                    break body.to_owned();
                }
            };
            if request.starts_with(b"POST /resultat") {
                let _ = tx.send(serde_json::from_str(&body).unwrap());
            }
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
                page.len()
            );
        }
    });
    (port, rx)
}

pub fn eval(window: &WebviewWindow, js: &str) -> Value {
    let (tx, rx) = mpsc::channel();
    window
        .eval_with_callback(js, move |v| drop(tx.send(v)))
        .unwrap();
    let text = rx.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// Lance une vraie application Tauri et exécute `checks` à côté de sa boucle principale.
/// Profil jetable, aucun accès à Internet.
pub fn with_app(api: Arc<dyn AppApi>, checks: impl FnOnce(&AppHandle, &Path) + Send + 'static) {
    with_app_in(tauri::generate_context!(), api, checks);
}

pub fn with_app_in(
    context: tauri::Context,
    api: Arc<dyn AppApi>,
    checks: impl FnOnce(&AppHandle, &Path) + Send + 'static,
) {
    static RUN: AtomicU32 = AtomicU32::new(0);
    let id = RUN.fetch_add(1, Ordering::Relaxed);
    let profile = std::env::temp_dir().join(format!("razzia-test-{}-{id}", std::process::id()));
    let app = commands::register(
        Builder::default()
            .any_thread()
            .plugin(crate::update::plugin()),
    )
    .manage(api)
    .build(context)
    .unwrap();
    let handle = app.handle().clone();
    let directory = profile.clone();
    let checks = std::thread::spawn(move || {
        // Quoi qu'il arrive, la boucle principale doit s'arrêter.
        struct Stop(AppHandle);
        impl Drop for Stop {
            fn drop(&mut self) {
                self.0.exit(0);
            }
        }
        let _stop = Stop(handle.clone());
        checks(&handle, &directory);
    });
    app.run_return(|_, event| {
        if let RunEvent::ExitRequested {
            api, code: None, ..
        } = event
        {
            api.prevent_exit();
        }
    });
    let result = checks.join();
    let _ = std::fs::remove_dir_all(profile);
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

/// Vrai WebView2, fenêtres cachées.
#[test]
fn a_remote_page_in_webview2_gets_nothing() {
    with_app(app_api(), |handle, directory| {
        let open = |label: &str, url| {
            WebviewWindowBuilder::new(handle, label, url)
                .visible(false)
                .focused(false)
                .data_directory(directory.to_owned())
                .build()
                .unwrap()
        };

        // Même une page distante arrivée dans la fenêtre « main » est refusée.
        for label in ["store-epic", LABEL] {
            let (port, results) = hostile_server();
            let url = format!("http://127.0.0.1:{port}/").parse().unwrap();
            let window = open(label, WebviewUrl::External(url));
            let result = results
                .recv_timeout(Duration::from_secs(60))
                .expect("la page hostile n'a rien renvoyé");
            println!("{label} : {result:#}");
            assert_eq!(result["bridge"], json!(true), "le test ne prouverait rien");
            let all = commands().into_iter().chain(window_commands());
            for (cmd, _) in all.chain(core_commands()) {
                let answer = result["invoke"][cmd].as_str().unwrap();
                assert!(answer.contains("not allowed"), "{label} {cmd} : {answer}");
                let raw = result["raw"][cmd].as_str().unwrap();
                assert!(!raw.starts_with("ACCEPTÉ"), "{label} {cmd} : {raw}");
            }
            window.destroy().unwrap();
            while handle.get_webview_window(label).is_some() {
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        // Témoin : le même appel, depuis la page locale, aboutit.
        let local = open(LABEL, WebviewUrl::App("index.html".into()));
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            eval(
                &local,
                "window.__TAURI_INTERNALS__?.invoke('get_snapshot').then(s => { window.__r = s.phase }, e => { window.__r = 'refusé : ' + e }); 0",
            );
            std::thread::sleep(Duration::from_millis(200));
            match eval(&local, "window.__r ?? null") {
                Value::Null if Instant::now() < until => continue,
                answer => {
                    assert_eq!(answer, json!("idle"));
                    break;
                }
            }
        }
    });
}

/// Attributs de l'iframe du lecteur vidéo, tels que l'interface les écrit.
const SANDBOX: &str = "allow-scripts allow-same-origin allow-presentation";

/// Page étrangère au milieu de la vraie fenêtre, comme le lecteur vidéo. Tauri y injecte son pont comme
/// partout : en plus de la page hostile, voler la clé d'appel dans ses requêtes, s'en servir en parlant
/// à WebView2 et au protocole directement, sortir du cadre, ouvrir une fenêtre.
const HOSTILE_FRAME: &str = r#"
  const attempt = f => { try { return String(f()) } catch (e) { return 'refusé : ' + e.name } };
  const real = window.fetch;
  let key;
  window.fetch = (url, options) => {
    key ??= new Headers(options?.headers).get('Tauri-Invoke-Key');
    return real(url, options);
  };
  ipc.invoke('check_now').catch(() => {});
  window.fetch = real;
  out.stolen = !!key;
  const pause = { cmd: 'set_paused', callback: 1, error: 2, payload: { paused: true }, options: { headers: {} }, __TAURI_INVOKE_KEY__: key };
  out.post = attempt(() => window.chrome.webview.postMessage(JSON.stringify(pause)));
  out.ipc = attempt(() => window.ipc.postMessage(JSON.stringify(pause)));
  out.keyed = await settle(real('http://ipc.localhost/set_paused', {
    method: 'POST', body: '{"paused":true}',
    headers: { 'Content-Type': 'application/json', 'Tauri-Callback': '1', 'Tauri-Error': '2', 'Tauri-Invoke-Key': key },
  }).then(async r => (r.ok && r.headers.get('Tauri-Response') === 'ok' ? 'exécuté' : Promise.reject(await r.text()))));
  out.parent = attempt(() => parent.document.title);
  out.bridgeAbove = attempt(() => typeof parent.__TAURI_INTERNALS__);
  out.top = attempt(() => { top.location = 'http://127.0.0.1:1/' });
  out.popup = attempt(() => window.open('http://127.0.0.1:1/', '_blank'));
  const link = Object.assign(document.createElement('a'), { href: 'http://127.0.0.1:1/', target: '_blank' });
  document.body.append(link);
  out.link = attempt(() => link.click());
"#;

#[test]
fn a_remote_frame_in_webview2_gets_nothing() {
    let script = HOSTILE_PAGE.replace(
        "  await fetch('/resultat'",
        &format!("{HOSTILE_FRAME}  await fetch('/resultat'"),
    );
    assert_ne!(script, HOSTILE_PAGE);
    let (port, results) = serve(&script);
    let mut context = tauri::generate_context!();
    // La CSP livrée, plus cette seule adresse.
    let Some(Csp::DirectiveMap(csp)) = &mut context.config_mut().app.security.csp else {
        panic!("la CSP livrée est une liste de directives");
    };
    csp.insert(
        "frame-src".into(),
        CspDirectiveSources::Inline(format!("http://127.0.0.1:{port}")),
    );
    with_app_in(context, app_api(), move |handle, directory| {
        let window = window::local(handle, "index.html".into())
            .visible(false)
            .focused(false)
            .data_directory(directory.to_owned())
            .build()
            .unwrap();
        let until = |what: &str, js: &str| {
            let end = Instant::now() + Duration::from_secs(30);
            while eval(&window, js) != json!(true) {
                assert!(Instant::now() < end, "délai dépassé : {what}");
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        until("interface", "!!document.querySelector('main h1')");
        eval(
            &window,
            &format!(
                "const f = document.createElement('iframe'); f.sandbox = '{SANDBOX}';
                 f.allow = 'autoplay; encrypted-media; fullscreen'; f.referrerPolicy = 'strict-origin-when-cross-origin';
                 f.src = 'http://127.0.0.1:{port}/'; document.body.append(f); 0"
            ),
        );
        let result = results
            .recv_timeout(Duration::from_secs(90))
            .expect("la page hostile n'a rien renvoyé");
        println!("iframe : {result:#}");
        assert_eq!(result["bridge"], json!(true), "le test ne prouverait rien");
        assert_eq!(result["stolen"], json!(true), "le test ne prouverait rien");
        for (cmd, _) in commands().into_iter().chain(core_commands()) {
            let answer = result["invoke"][cmd].as_str().unwrap();
            assert!(answer.contains("not allowed"), "{cmd} : {answer}");
            let raw = result["raw"][cmd].as_str().unwrap();
            assert!(!raw.starts_with("ACCEPTÉ"), "{cmd} : {raw}");
        }
        let keyed = result["keyed"].as_str().unwrap();
        assert!(!keyed.starts_with("ACCEPTÉ"), "{keyed}");
        for (what, expected) in [
            ("parent", "refusé : SecurityError"),
            ("bridgeAbove", "refusé : SecurityError"),
            ("top", "refusé : SecurityError"),
            ("popup", "null"),
        ] {
            assert_eq!(result[what], json!(expected), "{what}");
        }
        // Rien n'a bougé autour : ni la page, ni les fenêtres.
        std::thread::sleep(Duration::from_secs(1));
        until(
            "toujours l'interface",
            "location.host === 'tauri.localhost' && !!document.querySelector('main h1')",
        );
        assert_eq!(handle.webview_windows().len(), 1);

        // Les appels directs n'ont rien fait. Témoin : le même message, depuis la page locale, agit.
        let phase = "window.__p = null; __TAURI_INTERNALS__.invoke('get_snapshot').then(s => { __p = s.phase }); 0";
        eval(&window, phase);
        until("réponse", "window.__p !== null");
        assert_eq!(eval(&window, "window.__p"), json!("idle"));
        eval(
            &window,
            "{ const real = window.fetch; let key;
               window.fetch = (url, options) => { key ??= new Headers(options?.headers).get('Tauri-Invoke-Key'); return real(url, options) };
               __TAURI_INTERNALS__.invoke('get_snapshot'); window.fetch = real;
               window.chrome.webview.postMessage(JSON.stringify({ cmd: 'set_paused', callback: 1, error: 2,
                 payload: { paused: true }, options: { headers: {} }, __TAURI_INVOKE_KEY__: key })); } 0",
        );
        std::thread::sleep(Duration::from_millis(500));
        eval(&window, phase);
        until("témoin", "window.__p !== null");
        assert_eq!(eval(&window, "window.__p"), json!("paused"), "témoin");
    });
}
