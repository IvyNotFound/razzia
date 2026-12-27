//! Vrai WebView2, caché, sur des pages locales et des profils jetables. Aucun compte, aucun accès
//! à une boutique.
//!
//! Les pages viennent de `https://fixture.localhost`, servi par l'application : les scripts des
//! connecteurs s'y exécutent tels quels, dans un vrai document.

use crate::{
    epic, gog,
    tab::{Browser, Site, Tab, View},
    webview::{ALIVE, Webviews},
};
use razzia_contracts::{
    offer::{AccountId, StoreId},
    store::{FinalClickPermit, StoreError},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{Mutex, OnceLock, mpsc},
    time::Duration,
};
use tauri::{
    AppHandle, Builder, Manager, RunEvent,
    http::Response,
    test::{mock_context, noop_assets},
};
use url::Url;

static SITE: Site = Site {
    store: StoreId::Epic,
    name: "Pages locales",
    host: "fixture.localhost",
    allowed: &["fixture.localhost"],
    blocked: &["cart", "checkout"],
};

static PAGES: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

/// Une seule boucle d'événements par processus, partagée par tous les tests.
fn app() -> AppHandle {
    static APP: OnceLock<AppHandle> = OnceLock::new();
    APP.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let app = Builder::default()
                .any_thread()
                .register_uri_scheme_protocol("fixture", |_, request| {
                    let pages = PAGES.lock().unwrap();
                    let page = pages.as_ref().and_then(|p| p.get(request.uri().path()));
                    Response::builder()
                        .status(if page.is_some() { 200 } else { 404 })
                        .header("Content-Type", "text/html; charset=utf-8")
                        .body(page.cloned().unwrap_or_default().into_bytes())
                        .unwrap()
                })
                .build(mock_context(noop_assets()))
                .unwrap();
            tx.send(app.handle().clone()).unwrap();
            app.run_return(|_, event| {
                if let RunEvent::ExitRequested { api, .. } = event {
                    api.prevent_exit();
                }
            });
        });
        rx.recv().unwrap()
    })
    .clone()
}

fn url(path: &str) -> Url {
    Url::parse(&format!("https://fixture.localhost{path}")).unwrap()
}

/// Publie une page sous un chemin propre au test.
fn publish(path: &str, body: &str) -> Url {
    let page = format!("<!doctype html><html lang=fr><meta charset=utf-8><body>{body}</body>");
    let key = path.split('?').next().unwrap().to_owned();
    PAGES
        .lock()
        .unwrap()
        .get_or_insert_default()
        .insert(key, page);
    url(path)
}

/// Profils jetables, un dossier par test.
struct Lab {
    root: PathBuf,
    browser: Webviews,
    account: AccountId,
}

impl Lab {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("razzia-{}-{name}", std::process::id()));
        Self {
            browser: Webviews::new(app(), root.clone()),
            root,
            account: AccountId::default(),
        }
    }

    async fn tab(&self, url: Url) -> Tab {
        self.tab_in(View::Hidden, url).await
    }

    async fn tab_in(&self, view: View, url: Url) -> Tab {
        let page = self.browser.open(&SITE, &self.account, url, view);
        Tab::new(page.await.unwrap(), &SITE, Duration::from_secs(5))
    }

    fn profile(&self) -> PathBuf {
        self.root.join("epic").join("default")
    }

    /// Contextes de fenêtre encore retenus, par le filtre par exemple.
    fn alive(&self) -> usize {
        let all = ALIVE.lock().unwrap();
        let mine = all.iter().filter(|(dir, _)| *dir == self.profile());
        mine.filter(|(_, w)| w.strong_count() > 0).count()
    }

    async fn done(self) {
        self.browser.erase(&SITE, &self.account).await.unwrap();
        let _ = std::fs::remove_dir_all(self.root);
    }
}

/// Visibilité des fenêtres qui affichent une page dont le chemin commence ainsi.
fn windows(path: &str) -> Vec<bool> {
    app()
        .webview_windows()
        .values()
        .filter(|w| w.url().is_ok_and(|u| u.path().starts_with(path)))
        .map(|w| w.is_visible().unwrap())
        .collect()
}

async fn wait(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

async fn value(tab: &Tab, js: &str) -> Value {
    tab.read("essai", Value::Null, js, |_: &Value| true)
        .await
        .unwrap_or_else(|e| panic!("{js} : {e}"))
}

const FINAL: &str =
    "<button onclick='window.clicks=(window.clicks??0)+1'>Ajouter à la bibliothèque</button>";
const CLICKS: &str = "return window.clicks ?? 0;";

fn order_args(title: &str) -> Value {
    json!({ "title": title, "button": "Ajouter à la bibliothèque" })
}

/// Total rendu au garde pour une page de commande.
async fn order(lab: &Lab, path: &str, title: &str, body: &str) -> (epic::Order, Option<String>) {
    let page = publish(path, &format!("{body}{FINAL}"));
    let tab = lab.tab(page).await;
    let order: epic::Order = tab
        .read("commande", order_args(title), epic::ORDER_JS, |_| true)
        .await
        .unwrap();
    tab.close().await;
    let total = order.total();
    (order, total)
}

#[tokio::test(flavor = "multi_thread")]
async fn every_amount_of_the_epic_order_counts() {
    let lab = Lab::new("montants");
    let zero = Some("0,00 €");
    let due = Some("8,99 €");
    let cases: &[(&str, Option<&str>)] = &[
        ("<p>Jeu</p><p>0,00&nbsp;€</p>", zero),
        ("<p>Jeu</p><p>Total</p><p>0,00 €</p>", zero),
        ("<p>Jeu</p><p>Total : 0,00 €</p><p>0,00 €</p>", zero),
        // L'ancien prix est reconnu à son style, et à rien d'autre.
        ("<p>Jeu</p><s>13,49 €</s><p>0,00 €</p>", zero),
        (
            "<p>Jeu</p><p style='text-decoration:line-through'><b>13,49 €</b></p><p>0,00 €</p>",
            zero,
        ),
        ("<p>Jeu</p><p>Prix 8,99 €</p><p>0,00 €</p>", due),
        ("<p>Jeu</p><s>au lieu de 8,99 €</s><p>0,00 €</p>", due),
        ("<p>Jeu</p><p>Total</p><p>8,99 €</p>", due),
        (
            "<p>Jeu</p><p>0,00 €</p><p>En continuant, vous souscrivez un abonnement mensuel renouvelé à 8,99 €</p>",
            due,
        ),
        (
            "<p>Jeu</p><p>0,00 €</p><p><span>8</span><span>,99</span> <span>€</span></p>",
            due,
        ),
        (
            "<p>Jeu</p><p>0,00 €</p><p>8,99<br>€</p>",
            due.map(|_| "8,99 €"),
        ),
        (
            "<p>Jeu</p><p>0,00 €</p><p>puis $8.99 par mois</p>",
            Some("$8.99"),
        ),
        (
            "<p>Jeu</p><p>0,00 €</p><p>puis 8,99 euros</p>",
            Some("8,99 euros"),
        ),
        (
            "<p>Jeu</p><p>0,00 €</p><p>1 299,00 €</p>",
            Some("1 299,00 €"),
        ),
        // Moyen de paiement : jamais lu, et suffisant pour refuser.
        (
            "<p>Jeu</p><p>Montant prélevé sur votre carte : 8,99 €</p><p>Total</p><p>0,00 €</p>",
            None,
        ),
        (
            "<p>Jeu</p><p>Total</p><p>8,99 € (carte)</p><p>0,00 €</p>",
            None,
        ),
        (
            "<p>Jeu</p><p>0,00 €</p><iframe src='/vide' width=300 height=200></iframe>",
            None,
        ),
        (
            "<p>Jeu</p><p>Total</p><p>0,00 €</p><p>Total</p><p>0,00 €</p>",
            None,
        ),
        ("<p>Jeu</p><p>Gratuit</p>", None),
    ];
    for (i, (body, expected)) in cases.iter().enumerate() {
        let path = format!("/{i}/purchase?offers=1-aaaa-bbbb");
        let (seen, total) = order(&lab, &path, "Jeu", body).await;
        assert_eq!(total.as_deref(), *expected, "{body}");
        let told = serde_json::to_string(&seen).unwrap();
        assert!(!told.contains("carte"), "ligne privée sortie de la page");
    }
    // Un montant caché dans un composant de la page compte aussi.
    let shadow = "<p>Jeu</p><p>0,00 €</p><div id=h></div><script>h.attachShadow({mode:'open'}).innerHTML='<p>8,99 €</p>'</script>";
    let (_, total) = order(&lab, "/ombre/purchase?offers=1-aaaa-bbbb", "Jeu", shadow).await;
    assert_eq!(total.as_deref(), due);
    lab.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn titles_that_look_private_are_still_found() {
    let lab = Lab::new("titres");
    for (i, title) in ["Wildcard", "Card Shark", "Discarded", "Cartel Tycoon"]
        .iter()
        .enumerate()
    {
        let body = format!("<h1>{title}</h1><p>0,00 €</p>");
        let path = format!("/t{i}/purchase?offers=1-aaaa-bbbb");
        let (seen, total) = order(&lab, &path, title, &body).await;
        let seen = serde_json::to_value(seen).unwrap();
        assert_eq!(seen["titled"], json!(true), "{title}");
        assert_eq!(seen["offers"], json!(["1-aaaa-bbbb"]));
        assert_eq!(total.as_deref(), Some("0,00 €"));
        let path = format!("/u{i}/purchase");
        let (seen, _) = order(&lab, &path, "Autre", &body).await;
        assert_eq!(serde_json::to_value(seen).unwrap()["titled"], json!(false));
    }
    lab.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_epic_click_happens_once_and_only_on_the_same_order() {
    let lab = Lab::new("clic-epic");
    let page = publish(
        "/clic/purchase?offers=1-aaaa-bbbb",
        &format!("<p>Jeu</p><p id=prix>0,00 €</p>{FINAL}"),
    );
    let changes = [
        "prix.textContent = '8,99 €'",
        "document.body.append(document.createElement('iframe'))",
        "document.body.insertAdjacentHTML('beforeend', '<input type=checkbox>')",
        "document.body.insertAdjacentHTML('beforeend', '<button>Tout accepter</button>')",
        "document.querySelector('button').disabled = true",
        "history.replaceState(null, '', '?offers=1-aaaa-cccc')",
    ];
    for change in changes {
        let tab = lab.tab(page.clone()).await;
        let mut args = order_args("Jeu");
        args["order"] = value_with(&tab, &args, epic::ORDER_JS).await;
        value(&tab, &format!("{change}; return 1;")).await;
        let out = tab
            .final_click(args, epic::CLICK_JS, FinalClickPermit::after_commit())
            .await;
        assert!(
            matches!(out, Err(StoreError::StoreChanged { .. })),
            "{change}"
        );
        assert_eq!(value(&tab, CLICKS).await, json!(0), "{change}");
        tab.close().await;
    }
    let tab = lab.tab(page).await;
    let mut args = order_args("Jeu");
    args["order"] = value_with(&tab, &args, epic::ORDER_JS).await;
    let permit = FinalClickPermit::after_commit();
    assert!(tab.final_click(args, epic::CLICK_JS, permit).await.is_ok());
    assert_eq!(value(&tab, CLICKS).await, json!(1));
    tab.close().await;
    lab.done().await;
}

async fn value_with(tab: &Tab, args: &Value, js: &str) -> Value {
    tab.read("essai", args.clone(), js, |_: &Value| true)
        .await
        .unwrap()
}

fn waiver(body: &str, buttons: &str) -> String {
    format!(
        "<div role=dialog><h2>{}</h2><p>{body} <a href=x>En savoir plus</a></p><div>{buttons}</div></div>",
        super::epic::TITLE
    )
}

const ACCEPT: &str = "<button>Annuler</button><button onclick='window.clicks=1'>J'accepte</button>";
const COOKIES: &str = "<div id=onetrust-banner-sdk><h2>Cookies</h2><button onclick='window.clicks=1'>Tout accepter</button>";

#[tokio::test(flavor = "multi_thread")]
async fn only_the_known_waiver_is_recognised_and_accepted() {
    let lab = Lab::new("renonciation");
    let known = waiver(super::epic::BODY, ACCEPT);
    let cookies = format!("{COOKIES}</div>");
    for (i, (body, expected)) in [
        (known.clone(), true),
        // Un bandeau de cookies affiché en même temps ne compte pas.
        (format!("{cookies}{known}"), true),
        (waiver("Vous acceptez d'être débité.", ACCEPT), false),
        (
            waiver(super::epic::BODY, &ACCEPT.replace("Annuler", "Payer")),
            false,
        ),
        (
            waiver(super::epic::BODY, &format!("{ACCEPT}<input type=checkbox>")),
            false,
        ),
        (format!("{known}<button>Accepter</button>"), false),
    ]
    .into_iter()
    .enumerate()
    {
        let tab = lab.tab(publish(&format!("/d{i}"), &body)).await;
        let seen = value(&tab, epic::DIALOG_JS).await;
        assert_eq!(epic::is_waiver(&seen), expected, "{body}");
        if expected {
            // La fenêtre change avant l'acceptation : aucun clic.
            let args = json!({ "dialog": seen["dialog"] });
            value(
                &tab,
                "document.querySelector('[role=dialog] p').append(' et payer'); return 1;",
            )
            .await;
            assert_eq!(value_with(&tab, &args, epic::ACCEPT_JS).await, json!(false));
            assert_eq!(value(&tab, CLICKS).await, json!(0));
            let args = json!({ "dialog": value(&tab, epic::DIALOG_JS).await["dialog"] });
            assert_eq!(value_with(&tab, &args, epic::ACCEPT_JS).await, json!(true));
            assert_eq!(value(&tab, CLICKS).await, json!(1));
        }
        tab.close().await;
    }
    let tab = lab.tab(publish("/cookies", &cookies)).await;
    assert_eq!(
        value(&tab, epic::DIALOG_JS).await,
        json!({ "dialog": null })
    );
    tab.close().await;
    lab.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_cookie_banner_is_only_ever_refused() {
    let lab = Lab::new("cookies");
    let refuse = "<button onclick='window.refused=1;document.getElementById(\"onetrust-banner-sdk\").remove()'>Tout refuser</button>";
    for (i, (body, cleared)) in [
        (String::new(), true),
        (format!("{COOKIES}{refuse}</div>"), true),
        (format!("{COOKIES}</div>"), false),
        (format!("{COOKIES}{refuse}{refuse}</div>"), false),
        (format!("{COOKIES}<button>Paramètres</button></div>"), false),
    ]
    .into_iter()
    .enumerate()
    {
        let tab = lab.tab(publish(&format!("/c{i}"), &body)).await;
        let out = epic::Epic.clear_cookies(&tab).await;
        assert_eq!(out.is_ok(), cleared, "{body}");
        assert_eq!(value(&tab, CLICKS).await, json!(0), "accepté : {body}");
        tab.close().await;
    }
    lab.done().await;
}

fn giveaway(extra: &str) -> String {
    format!(
        "<div selenium-id=giveawaySection><a selenium-id=giveawayOverlayLink href='https://www.gog.com/en/game/memoria'></a>
         <div selenium-id=giveawayHeader><span>Giveaway:</span> Claim Memoria and don't miss the best GOG offers! </div>
         <button selenium-id=giveawayButton onclick='window.clicks=(window.clicks??0)+1'> Add to library <span></span></button>{extra}</div>"
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn the_gog_click_happens_once_and_only_on_the_same_banner() {
    let lab = Lab::new("clic-gog");
    let page = publish("/gog", &giveaway(""));
    for change in [
        "document.querySelector('[selenium-id=giveawayHeader]').textContent = 'Giveaway: Claim Autre'",
        "document.querySelector('a').href = 'https://www.gog.com/en/game/autre'",
        "document.querySelector('button').textContent = 'Buy now'",
        "document.querySelector('button').disabled = true",
        "document.querySelector('div').insertAdjacentHTML('beforeend', '<a href=\"/en/checkout\">x</a>')",
        "document.querySelector('div').append(document.querySelector('button').cloneNode(true))",
    ] {
        let tab = lab.tab(page.clone()).await;
        let args = json!({ "banner": value(&tab, gog::BANNER_JS).await });
        value(&tab, &format!("{change}; return 1;")).await;
        let permit = FinalClickPermit::after_commit();
        let out = tab.final_click(args, gog::CLICK_JS, permit).await;
        assert!(
            matches!(out, Err(StoreError::StoreChanged { .. })),
            "{change}"
        );
        assert_eq!(value(&tab, CLICKS).await, json!(0), "{change}");
        tab.close().await;
    }
    let tab = lab.tab(page).await;
    let args = json!({ "banner": value(&tab, gog::BANNER_JS).await });
    let permit = FinalClickPermit::after_commit();
    assert!(tab.final_click(args, gog::CLICK_JS, permit).await.is_ok());
    assert_eq!(value(&tab, CLICKS).await, json!(1));
    tab.close().await;

    let cart = lab
        .tab(publish(
            "/gog-panier",
            &giveaway("<a href='/en/cart'>x</a>"),
        ))
        .await;
    assert_eq!(value(&cart, gog::BANNER_JS).await["payment"], json!(true));
    cart.close().await;
    lab.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unticking_only_touches_a_ticked_known_box() {
    let lab = Lab::new("cases");
    let key = |c: &str| c.repeat(36);
    let line = |c: &str, on: &str| {
        format!(
            "<input type=checkbox {on} ng-change=\"changeSubscriptionChannel('{}')\">",
            key(c)
        )
    };
    let body = format!(
        "{}{}<input type=checkbox checked>",
        line("a", "checked"),
        line("b", "")
    );
    let tab = lab.tab(publish("/cases", &body)).await;
    let states =
        |a, b| json!([{ "key": key("a"), "enabled": a }, { "key": key("b"), "enabled": b }]);
    assert_eq!(value(&tab, gog::TOGGLES_JS).await, states(true, false));
    for (c, done) in [("b", false), ("c", false), ("a", true), ("a", false)] {
        let out = value_with(&tab, &json!({ "key": key(c) }), gog::UNTICK_JS).await;
        assert_eq!(out, json!(done), "{c}");
    }
    assert_eq!(value(&tab, gog::TOGGLES_JS).await, states(false, false));
    tab.close().await;
    lab.done().await;
}

/// Serveur local étranger à la boutique : note chaque requête reçue.
fn stranger() -> (u16, &'static Mutex<Vec<String>>) {
    static HITS: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for socket in listener.incoming() {
            let mut socket = socket.unwrap();
            let _ = socket.set_read_timeout(Some(Duration::from_secs(1)));
            let mut buffer = [0; 4096];
            let n = socket.read(&mut buffer).unwrap_or(0);
            let request = String::from_utf8_lossy(&buffer[..n]).into_owned();
            let line = request.lines().next().unwrap_or("").to_owned();
            HITS.lock().unwrap().push(line);
            let _ = write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
            );
        }
    });
    (port, &HITS)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hidden_window_goes_nowhere_else() {
    let lab = Lab::new("navigation");
    let (port, _) = stranger();
    let tab = lab.tab(publish("/nav-a", "<p>a</p>")).await;
    assert_eq!(windows("/nav-"), [false], "fenêtre cachée");

    let blocked = [
        format!("http://127.0.0.1:{port}/x"),
        "https://autre.localhost/x".into(),
        "https://fixture.localhost/en/cart/x".into(),
        "https://fixture.localhost/checkout".into(),
    ];
    publish("/en/cart/x", "panier");
    publish("/checkout", "paiement");
    for target in &blocked {
        value(&tab, &format!("location.href = '{target}'; return 1;")).await;
        wait(700).await;
        assert_eq!(
            value(&tab, "return location.pathname;").await,
            json!("/nav-a"),
            "{target}"
        );
        assert!(tab.goto(Url::parse(target).unwrap()).await.is_err());
    }
    // Aucune autre fenêtre, même vers une page permise.
    publish("/nav-b", "<p>b</p>");
    let popup = value(&tab, "return window.open('/nav-b') === null;").await;
    assert_eq!(popup, json!(true));
    wait(1000).await;
    assert_eq!(
        value(&tab, "return location.pathname;").await,
        json!("/nav-a")
    );
    assert_eq!(windows("/nav-"), [false]);

    tab.goto(url("/nav-b")).await.unwrap();
    assert_eq!(
        value(&tab, "return location.pathname;").await,
        json!("/nav-b")
    );
    tab.close().await;
    assert!(
        windows("/nav-").is_empty(),
        "fenêtre détruite avant le retour"
    );
    lab.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_downloaded() {
    let lab = Lab::new("telechargement");
    let name = format!("razzia-test-{}.txt", std::process::id());
    let target = app().path().download_dir().unwrap().join(&name);
    let link = format!("<a download='{name}'>x</a>");
    let tab = lab.tab(publish("/fichier", &link)).await;
    let js = "const a = document.querySelector('a'); a.href = URL.createObjectURL(new Blob(['x'])); a.click(); return 1;";
    value(&tab, js).await;
    wait(2500).await;
    let written = target.exists();
    let _ = std::fs::remove_file(target);
    assert!(!written);
    tab.close().await;
    lab.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_waits_for_the_real_destruction() {
    let lab = Lab::new("fermeture");
    let page = publish("/fermeture", "x");
    let open = lab.browser.open(&SITE, &lab.account, page, View::Hidden);
    let mut page = open.await.unwrap();
    page.close().await;
    // `page` existe encore : c'est bien `close` qui a détruit la fenêtre, pas l'abandon.
    let gone = tokio::time::timeout(Duration::from_millis(50), page.closed()).await;
    assert!(gone.is_ok());
    assert!(windows("/fermeture").is_empty());
    drop(page);
    lab.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_abandoned_window_is_destroyed() {
    let lab = Lab::new("abandon");
    let tab = lab.tab(publish("/abandon", "x")).await;
    assert_eq!(windows("/abandon").len(), 1);
    drop(tab);
    wait(1000).await;
    assert!(windows("/abandon").is_empty());
    lab.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn erasing_a_profile_forgets_the_session() {
    let lab = Lab::new("effacement");
    let page = publish("/session", "x");
    let tab = lab.tab(page.clone()).await;
    value(&tab, "localStorage.session = 'oui'; return 1;").await;
    tab.close().await;
    let tab = lab.tab(page.clone()).await;
    let kept = value(&tab, "return localStorage.session ?? 'rien';").await;
    assert_eq!(kept, json!("oui"), "le profil est persistant");
    tab.close().await;

    assert!(lab.profile().exists());
    lab.browser.erase(&SITE, &lab.account).await.unwrap();
    wait(1500).await;
    assert!(!lab.profile().exists());
    let tab = lab.tab(page).await;
    let kept = value(&tab, "return localStorage.session ?? 'rien';").await;
    assert_eq!(kept, json!("rien"));
    tab.close().await;
    lab.done().await;
}

/// Une navigation annulée partait quand même vers le serveur, cookies compris.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_request_never_reaches_the_server() {
    let lab = Lab::new("requetes");
    let (port, hits) = stranger();
    let base = format!("http://127.0.0.1:{port}/refus");
    // Le serveur répond et note bien ce qu'il reçoit.
    let probe = std::net::TcpStream::connect(("127.0.0.1", port));
    probe
        .unwrap()
        .write_all(b"GET /refus-temoin HTTP/1.1\r\n\r\n")
        .unwrap();
    wait(300).await;
    let mine = || {
        let hits = hits.lock().unwrap();
        hits.iter()
            .filter(|h| h.contains("/refus"))
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(mine(), ["GET /refus-temoin HTTP/1.1"]);

    let tab = lab.tab(publish("/requetes", "<p>x</p>")).await;
    for js in [
        format!("location.href = '{base}-navigation'"),
        format!(
            "const f = document.createElement('form'); f.method = 'post'; f.action = '{base}-formulaire'; document.body.append(f); f.submit()"
        ),
        format!(
            "const i = document.createElement('iframe'); i.src = '{base}-cadre'; document.body.append(i)"
        ),
        format!(
            "const i = document.createElement('iframe'); i.srcdoc = `<iframe src='{base}-imbrique'></iframe><img src='{base}-image'>`; document.body.append(i)"
        ),
        format!("fetch('{base}-fetch', {{ mode: 'no-cors' }}).catch(() => 0)"),
        format!(
            "new Worker(URL.createObjectURL(new Blob([`fetch('{base}-worker', {{ mode: 'no-cors' }})`])))"
        ),
        format!("window.open('{base}-fenetre')"),
    ] {
        value(&tab, &format!("{js}; return 1;")).await;
        wait(400).await;
    }
    wait(1000).await;
    assert_eq!(mine(), ["GET /refus-temoin HTTP/1.1"]);
    assert_eq!(
        value(&tab, "return location.pathname;").await,
        json!("/requetes")
    );
    tab.close().await;
    lab.done().await;
}

const STATUS: &str = "
    const at = async u => (await fetch(u)).status;
    const frame = await new Promise(done => {
        const i = document.createElement('iframe');
        i.onload = () => done(i.contentDocument?.body?.innerText ?? '');
        i.src = '/cart/cadre'; document.body.append(i);
    });
    return { free: await at('/libre'), cart: await at('/cart/x'), upper: await at('/en/CheckOut'), frame };";

/// Sur l'hôte de la boutique, seuls le panier et le paiement sont coupés, dans la page
/// ouverte par un lien aussi. Rien ne survit à la fermeture, gestionnaire compris.
#[tokio::test(flavor = "multi_thread")]
async fn cart_requests_are_cut_and_everything_is_released_on_close() {
    let lab = Lab::new("panier");
    for path in ["/libre", "/cart/x", "/cart/cadre", "/en/CheckOut"] {
        publish(path, "servi");
    }
    let page = publish("/panier-a", "<p>a</p>");
    publish("/panier-b", "<p>b</p>");
    let expected = json!({ "free": 200, "cart": 403, "upper": 403, "frame": "" });
    let tab = lab.tab_in(View::AsUser, page).await;
    let seen: Value = tab.fetch("essai", Value::Null, STATUS).await.unwrap();
    assert_eq!(seen, expected);

    // Un lien « nouvelle fenêtre » remplace la page, s'il est permis.
    value(&tab, "window.open('/cart/x'); return 1;").await;
    wait(800).await;
    assert_eq!(
        value(&tab, "return location.pathname;").await,
        json!("/panier-a")
    );
    value(&tab, "window.open('/panier-b'); return 1;").await;
    wait(1200).await;
    assert_eq!(
        value(&tab, "return location.pathname;").await,
        json!("/panier-b")
    );
    assert_eq!(windows("/panier-"), [false], "une seule fenêtre, cachée");
    let seen: Value = tab.fetch("essai", Value::Null, STATUS).await.unwrap();
    assert_eq!(seen, expected, "page ouverte par un lien");

    assert!(lab.alive() > 0);
    tab.close().await;
    wait(1000).await;
    assert!(windows("/panier-").is_empty());
    assert_eq!(lab.alive(), 0);
    lab.done().await;
}
