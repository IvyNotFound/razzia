//! Real WebView2, hidden, on local pages and throwaway profiles. No account, no access to any
//! store.
//!
//! Pages come from `https://fixture.localhost`, served by the application: the connectors' scripts
//! run there unchanged, in a real document. The pages stay in French, like the store pages they
//! imitate.

use super::TestGuard;
use crate::{
    epic, gog,
    shop::{PATIENCE, Shop},
    tab::{Browser, Kind, Site, Tab, View},
    webview::{ALIVE, FAULTS, Fault, Webviews},
};
use razzia_contracts::{
    money::is_exactly_zero,
    offer::{AccountId, StoreId},
    store::{ClaimOutcome, FinalClickPermit, Refusal, Store, StoreError},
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
    name: "Local pages",
    host: "fixture.localhost",
    allowed: &["fixture.localhost", "accounts.localhost"],
    blocked: &["cart", "checkout"],
    pages: &[
        ("fixture.localhost", "/purchase", Kind::Order),
        (
            "fixture.localhost",
            "/id/login/switch-account",
            Kind::AccountChoice,
        ),
        ("fixture.localhost", "/id/login", Kind::Login),
        ("fixture.localhost", "/back/*", Kind::Home),
        ("fixture.localhost", "/end/order", Kind::Order),
        ("fixture.localhost", "/end/choice", Kind::AccountChoice),
        (
            "accounts.localhost",
            "/id/login/switch-account*",
            Kind::AccountChoice,
        ),
        ("accounts.localhost", "/id/login/password", Kind::Login),
        ("accounts.localhost", "/id/login/start-*", Kind::Login),
    ],
};

/// Paths asked for, in order.
static HITS: Mutex<Vec<String>> = Mutex::new(Vec::new());

static PAGES: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

/// A single event loop per process, shared by every test.
fn app() -> AppHandle {
    static APP: OnceLock<AppHandle> = OnceLock::new();
    APP.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let serve = |request: tauri::http::Request<Vec<u8>>| {
                HITS.lock().unwrap().push(request.uri().path().into());
                let pages = PAGES.lock().unwrap();
                let exact = request.uri().path_and_query().map_or("", |p| p.as_str());
                let page = pages
                    .as_ref()
                    .and_then(|p| p.get(exact).or_else(|| p.get(request.uri().path())));
                Response::builder()
                    .status(if page.is_some() { 200 } else { 404 })
                    .header("Content-Type", "text/html; charset=utf-8")
                    .body(page.cloned().unwrap_or_default().into_bytes())
                    .unwrap()
            };
            let app = Builder::default()
                .any_thread()
                .register_uri_scheme_protocol("fixture", move |_, request| serve(request))
                .register_uri_scheme_protocol("accounts", move |_, request| serve(request))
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

/// Publishes a page under a path of the test's own.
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

/// Throwaway profiles, one folder per test.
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
        // The application's own patience: a single lost answer already takes 5 s.
        Tab::new(page.await.unwrap(), &SITE, PATIENCE)
    }

    fn profile(&self) -> PathBuf {
        self.root.join("epic").join("default")
    }

    /// Window contexts still held, by the filter for example.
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

/// Visibility of the windows showing a page whose path starts like this.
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
    tab.read("trial", Value::Null, js, |_: &Value| true)
        .await
        .unwrap_or_else(|e| panic!("{js}: {e}"))
}

const FINAL: &str =
    "<button onclick='window.clicks=(window.clicks??0)+1'>Ajouter à la bibliothèque</button>";
const CLICKS: &str = "return window.clicks ?? 0;";

fn order_args(title: &str) -> Value {
    json!({ "title": title, "button": "Ajouter à la bibliothèque" })
}

/// Total handed to the guard for an order page.
async fn order(lab: &Lab, path: &str, title: &str, body: &str) -> (epic::Order, Option<String>) {
    read_order(lab, publish(path, &format!("{body}{FINAL}")), title).await
}

async fn read_order(lab: &Lab, page: Url, title: &str) -> (epic::Order, Option<String>) {
    let tab = lab.tab(page).await;
    let order: epic::Order = tab
        .read("order", order_args(title), epic::ORDER_JS, |_| true)
        .await
        .unwrap();
    tab.close().await;
    let total = order.total();
    (order, total)
}

/// Inverted rule: a single amount, zero, and nothing unexplained.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_fully_explained_zero_order_is_accepted() {
    let lab = Lab::new("amounts");
    let accepted = [
        "<p>Jeu</p><p>0,00&nbsp;€</p>",
        "<p>Jeu</p><p>Total</p><p>0,00 €</p>",
        "<p>Jeu</p><p>0,00 €</p><p>Aide</p><p>© 2004-2026, Epic Games, Inc.</p>",
        "<p>Joueur123</p><p>joueur42@exemple.test</p><p>Jeu</p><p>0,00 €</p>",
        "<p>Jeu</p><p>0,00 €</p><p>Conditions commerciales</p>",
        // The real page's button, alone or next to the final button.
        "<p>Jeu</p><p>0,00 €</p><p>Aide</p><p><button>TRY AGAIN</button></p><p>Fin</p>",
        "<p>Jeu</p><p>0,00 €</p><p>Aide</p><p><button>TRY AGAIN</button> <span>Aide</span></p>",
        // A currency in letters is a whole word.
        "<p>Europe</p><p>Joueur123</p><p>Jeu</p><p>0,00 €</p><p>Union européenne</p><p>Eurogamer, dollarama</p>",
        "<p>Jeu</p><p>0,00 €</p><div style='width:9px;height:9px'></div><div><img width=9 height=9></div>",
        "<p>Jeu</p><p>0,00 €</p><input type=hidden value=42>",
        "<p>Jeu</p><p>0,00 €</p><p style='display:none'>8,99 €</p>",
    ];
    for (i, body) in accepted.iter().enumerate() {
        let path = format!("/ok{i}/purchase?offers=1-aaaa-bbbb");
        let (seen, total) = order(&lab, &path, "Jeu", body).await;
        let total = total.unwrap_or_else(|| panic!("{body}: {seen:?}"));
        assert!(is_exactly_zero(&total), "{body}: {total}");
    }

    let z = "<p>Jeu</p><p>0,00 €</p>";
    let refused = [
        // Second amount, struck out or not.
        ("second", format!("{z}<p>8,99 €</p>")),
        ("zero second", format!("{z}<p>0,00 €</p>")),
        (
            "inside a sentence",
            format!("{z}<p>puis 8,99 € par mois</p>"),
        ),
        ("struck out", format!("{z}<s>13,49 €</s>")),
        (
            "struck out by the style",
            format!("{z}<p style='text-decoration:line-through'>13,49 €</p>"),
        ),
        (
            "alone and struck out",
            "<p>Jeu</p><p><s>0,00 €</s></p>".into(),
        ),
        (
            "transparent strike",
            format!("{z}<p style='text-decoration:line-through transparent'>8,99 €</p>"),
        ),
        (
            "hidden strike, visible due",
            format!("{z}<p>8,99 €</p><s style='display:none'>8,99 €</s>"),
        ),
        (
            "inherited strike not displayed",
            format!(
                "{z}<div style='text-decoration:line-through'><span style='display:inline-block'>8,99 €</span></div>"
            ),
        ),
        ("negative", format!("{z}<p>-13,49 €</p>")),
        // "Total" followed by an unrecognised number.
        ("total without a currency", format!("{z}<p>Total 8,99</p>")),
        (
            "total then line without a currency",
            format!("{z}<p>Total</p><p>8,99</p>"),
        ),
        ("total to pay", format!("{z}<p>Total à régler : 8,99</p>")),
        ("glued total", format!("{z}<p>Total8</p>")),
        // Currency unknown or placed in front.
        ("zloty", format!("{z}<p>49,99 zł</p>")),
        ("krone", format!("{z}<p>99 kr</p>")),
        ("code in front", format!("{z}<p>EUR 8,99</p>")),
        ("dollar", format!("{z}<p>$8.99</p>")),
        ("euros in letters", format!("{z}<p>8,99 euros</p>")),
        (
            "means of payment",
            format!("{z}<p>Prélevé sur votre carte : 8,99 €</p>"),
        ),
        ("balance", format!("{z}<p>Solde du compte</p><p>8,99 €</p>")),
        // Number glued to the price, split, or in superscript.
        ("0€99", "<p>Jeu</p><p>0€99</p>".into()),
        ("superscript", "<p>Jeu</p><p>0 €<sup>99</sup></p>".into()),
        ("Unicode superscript", "<p>Jeu</p><p>0 €⁹⁹</p>".into()),
        (
            "blocks 12 and ,00 €",
            "<p>Jeu</p><div style=display:flex><div>12</div><div>,00 €</div></div>".into(),
        ),
        (
            "blocks 1 and 0,00 €",
            "<p>Jeu</p><div style=display:flex><div>1</div><div>0,00 €</div></div>".into(),
        ),
        (
            "in a row 1 and 0,00 €",
            "<p>Jeu</p><p><span>1</span><span>0,00 €</span></p>".into(),
        ),
        (
            "blocks 8,99 and €",
            format!("{z}<div style=display:flex><div>8,99</div><div>€</div></div>"),
        ),
        ("€ then 8,99", format!("{z}<div>€</div><div>8,99</div>")),
        // Invisible or rare characters.
        ("zero width", format!("{z}<p>8,99&#8203;€</p>")),
        (
            "zero width inside the zero",
            "<p>Jeu</p><p>0,00&#8203; €</p>".into(),
        ),
        ("invisible without a digit", format!("{z}<p>a&#8203;b</p>")),
        ("thin space", format!("{z}<p>1&#8201;299,00 €</p>")),
        ("Arabic digits", format!("{z}<p>٨٫٩٩</p>")),
        // Outside ordinary text.
        (
            "pseudo-element",
            format!("{z}<style>.a::after{{content:'8,99 €'}}</style><p class=a></p>"),
        ),
        (
            "counter",
            format!(
                "{z}<style>.a::after{{counter-increment:n 8;content:counter(n)}}</style><p class=a></p>"
            ),
        ),
        ("field", format!("{z}<input value='8,99'>")),
        (
            "field placeholder",
            format!("{z}<input placeholder='8,99'>"),
        ),
        ("text area", format!("{z}<textarea>8,99</textarea>")),
        (
            "drawing",
            format!("{z}<svg width=200 height=40><text y=20>8,99 €</text></svg>"),
        ),
        ("canvas", format!("{z}<canvas width=90 height=20></canvas>")),
        // Components and frames.
        (
            "component",
            shadow(z, "a.innerHTML='<p>8,99 €</p>'", "open"),
        ),
        (
            "nested component",
            shadow(
                z,
                "a.innerHTML='<div id=k></div>';a.getElementById('k').attachShadow({mode:'open'}).innerHTML='<p>8,99 €</p>'",
                "open",
            ),
        ),
        (
            "closed component",
            shadow(z, "a.innerHTML='<p>8,99 €</p>'", "closed"),
        ),
        (
            "closed component with fallback",
            shadow(
                z,
                "h.textContent='repli';a.innerHTML='<p>8,99 €</p>'",
                "closed",
            ),
        ),
        (
            "closed custom element",
            format!(
                "{z}<x-prix></x-prix><script>customElements.define('x-prix',class extends HTMLElement{{connectedCallback(){{this.style.display='block';this.attachShadow({{mode:'closed'}}).innerHTML='<p>8,99 €</p>'}}}})</script>"
            ),
        ),
        (
            "frame",
            format!("{z}<iframe src='/vide' width=300 height=200></iframe>"),
        ),
        (
            "written frame",
            format!("{z}<iframe srcdoc='8,99 €'></iframe>"),
        ),
        (
            "frame inside a component",
            shadow(
                z,
                "a.innerHTML='<iframe width=300 height=200></iframe>'",
                "open",
            ),
        ),
        (
            "fake captcha",
            format!(
                "{z}<iframe src='https://hcaptcha.com.other.localhost/' width=300 height=50></iframe>"
            ),
        ),
        // Label and amount glued together by the read, which used to pass for an account name.
        (
            "glued subtotal",
            format!("{z}<p><span>Sous-total</span><span>12 €</span></p>"),
        ),
        (
            "glued subscription",
            format!("{z}<p><span>Abonnement</span><span>12</span> <span>€</span></p>"),
        ),
        (
            "glued delivery",
            format!("{z}<p><b>Livraison</b><b>5 EUR</b></p>"),
        ),
        (
            "glued unknown label",
            format!("{z}<p>Aide</p><p><span>Quelconque</span><span>12</span></p>"),
        ),
        (
            "unknown label, € below",
            format!("{z}<p>Aide</p><p>Quelconque12</p><p>€</p>"),
        ),
        ("name next to a currency", format!("{z}<p>Quelconque12</p>")),
        (
            "payment then €",
            format!("{z}<div>Paiement12</div><div>€</div>"),
        ),
        ("label alone", format!("{z}<p>Aide</p><p>Paiement12</p>")),
        ("fake address", format!("{z}<p>1@8,99 EUR</p>")),
        (
            "fake address without a currency",
            format!("{z}<p>Aide</p><p>1@8.99</p>"),
        ),
        (
            "address inside a sentence",
            format!("{z}<p>Aide</p><p>reste 12 pour a@exemple.test</p>"),
        ),
        (
            "copyright and currency",
            format!("{z}<p>Aide</p><p>© 2026 €</p>"),
        ),
        (
            "copyright and amount",
            format!("{z}<p>Aide</p><p>© 2026 Epic, 8,99</p>"),
        ),
        (
            "year outside a copyright",
            format!("{z}<p>Aide</p><p>soit 2026 ©</p>"),
        ),
        (
            "currency without a digit",
            format!("{z}<p>Huit euros par mois</p>"),
        ),
        ("glued euros", format!("{z}<p>12euros</p>")),
        ("EUR glued behind", format!("{z}<p>8,99EUR</p>")),
        ("EUR glued in front", format!("{z}<p>EUR8,99</p>")),
        (
            "euro in the singular",
            format!("{z}<p>Un euro par mois</p>"),
        ),
        ("dollars", format!("{z}<p>Dix DOLLARS</p>")),
        ("centimes", format!("{z}<p>dix centimes</p>")),
        (
            "name next to a currency in letters",
            format!("{z}<p>Aide</p><p>Quelconque12</p><p>Un euro</p>"),
        ),
        (
            "another title with Euro",
            format!("{z}<p>Euro Truck Simulator 2</p>"),
        ),
        // "TRY" stays the Turkish lira outside the exact button.
        (
            "button next to the price",
            format!("{z}<p><button>TRY AGAIN</button></p>"),
        ),
        (
            "TRY in front",
            format!("{z}<p>Aide</p><p><button>TRY 49</button></p>"),
        ),
        (
            "TRY behind",
            format!("{z}<p>Aide</p><p><button>49 TRY</button></p>"),
        ),
        (
            "TRY alone",
            format!("{z}<p>Aide</p><p><button>TRY</button></p>"),
        ),
        (
            "button and number",
            format!("{z}<p>Aide</p><p><button>TRY AGAIN 12</button></p>"),
        ),
        (
            "button followed by a number",
            format!("{z}<p>Aide</p><p><button>TRY AGAIN</button> 12</p>"),
        ),
        (
            "button followed by a currency",
            format!("{z}<p>Aide</p><p><button>TRY AGAIN</button> TRY</p>"),
        ),
        (
            "TRY AGAIN outside a button",
            format!("{z}<p>Aide</p><p>TRY AGAIN</p>"),
        ),
        (
            "TRY AGAIN as a fake button",
            format!("{z}<p>Aide</p><p role=button>TRY AGAIN</p>"),
        ),
        (
            "TRY AGAIN inside and outside a button",
            format!("{z}<p>Aide</p><p><button>TRY AGAIN</button></p><p>Aide</p><p>TRY AGAIN</p>"),
        ),
        (
            "hidden button, displayed text",
            format!(
                "{z}<p>Aide</p><button style='display:none'>TRY AGAIN</button><p>TRY AGAIN</p>"
            ),
        ),
        (
            "button under an amount due",
            format!("{z}<p>Aide</p><p>8,99 €</p><p><button>TRY AGAIN</button></p>"),
        ),
        (
            "button next to a number",
            format!("{z}<p>Aide</p><p><button>TRY AGAIN</button></p><p>Joueur123</p>"),
        ),
        ("symbol alone", format!("{z}<p>par mois : €</p>")),
        (
            "bullet",
            format!("{z}<style>li::marker{{content:'8,99 €'}}</style><ul><li>a</li></ul>"),
        ),
        (
            "numbered list",
            format!("{z}<ol start=9><li>€ par mois</li></ol>"),
        ),
        (
            "collapsed details",
            format!("{z}<details><summary>Voir</summary>8,99 €</details>"),
        ),
        (
            "described image",
            format!("{z}<img alt='8,99 €' width=90 height=20>"),
        ),
        ("O for zero", format!("{z}<p>1O,OO €</p>")),
        ("no amount", "<p>Jeu</p><p>Gratuit</p>".into()),
    ];
    // Four pages at a time: the list is long.
    let turn = |start: usize| {
        let (lab, refused) = (&lab, &refused);
        async move {
            for (i, (name, body)) in refused.iter().enumerate().skip(start).step_by(4) {
                let path = format!("/ko{i}/purchase?offers=1-aaaa-bbbb");
                let (seen, total) = order(lab, &path, "Jeu", body).await;
                let zero = total.as_deref().is_some_and(is_exactly_zero);
                assert!(!zero, "{name} accepted: {seen:?}");
                let told = serde_json::to_string(&seen).unwrap();
                assert!(!told.contains("carte") && !(name == &"balance" && told.contains("8,99")));
            }
        }
    };
    tokio::join!(turn(0), turn(1), turn(2), turn(3));
    lab.done().await;
}

fn shadow(before: &str, script: &str, mode: &str) -> String {
    format!(
        "{before}<div id=h></div><script>const a=h.attachShadow({{mode:'{mode}'}});{script}</script>"
    )
}

/// The notice, with its link to the EULA as on the real page.
fn linked_notice() -> String {
    super::epic::NOTICE.replace("CLUF", "<a href=x>CLUF</a>")
}

/// Shape of the real order, recorded on 2026-12-27. User name, identifiers and address are
/// invented. `name`: style of the account name.
fn real_order(title: &str, name: &str) -> String {
    format!(
        "<header style='display:flex'><div><span>P</span></div><p style='{name}'>pseudo42</p></header>
         <main><h1>{title}</h1><div><span>0,00&nbsp;€</span></div><p>Ce jeu est gratuit.</p>
         <div>{FINAL}</div><p><span>{notice}</span></p></main>
         <input type=hidden value=a1b2c3d4e5f6>
         <div role=region aria-label='Notifications (F8)' style='width:90px;height:9px'><ol></ol></div>
         <div style='visibility:hidden;opacity:0'><div style='display:none'><h2>Encore une étape</h2>
         <p>Remplissez l'enquête de sécurité ci-dessous</p><button>TRY AGAIN</button>
         <p>a1b2c3d4-0000</p><p>203.0.113.7</p></div></div>",
        notice = linked_notice(),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn the_shape_of_the_real_order_is_accepted() {
    let lab = Lab::new("real-shape");
    for (i, (title, name)) in [
        ("Bunnyhop", ""),
        // `innerText` returns the name as the style displays it, not as it is written.
        ("Bunnyhop", "text-transform:capitalize"),
        ("Bunnyhop", "text-transform:uppercase"),
        ("Messager des morts", ""),
        ("Monument Valley 3", "text-transform:capitalize"),
    ]
    .into_iter()
    .enumerate()
    {
        let page = publish(&format!("/real{i}/purchase"), &real_order(title, name));
        let (seen, total) = read_order(&lab, page, title).await;
        assert!(
            total.as_deref().is_some_and(is_exactly_zero),
            "{title}, {name}: {seen:?}"
        );
        let seen = serde_json::to_value(seen).unwrap();
        assert_eq!(seen["titled"], json!(true));
        assert_eq!(seen["notices"], json!([super::epic::NOTICE]));
    }
    let page = publish(
        "/wrongtitle/purchase",
        &real_order("Messager des morts", ""),
    );
    let (seen, _) = read_order(&lab, page, "Courier of the Dead").await;
    assert_eq!(serde_json::to_value(seen).unwrap()["titled"], json!(false));
    lab.done().await;
}

/// Notices recorded as displayed, and no tolerance for the number of another sentence.
#[tokio::test(flavor = "multi_thread")]
async fn the_notice_is_read_whole_and_excuses_nothing_else() {
    let lab = Lab::new("notice");
    let notice = super::epic::NOTICE;
    for (i, (extra, notices, explained)) in [
        (format!("<p>{notice}</p>"), json!([notice]), true),
        (
            format!("<p>{}</p>", notice.replace("18", "16")),
            json!([notice.replace("18", "16")]),
            true,
        ),
        (
            format!("<p>{notice}</p><p>{notice}</p>"),
            json!([notice, notice]),
            true,
        ),
        ("<p>Aide</p>".into(), json!([]), true),
        (
            format!("<p>{notice} Puis 8,99 €.</p>"),
            json!([format!("{notice} Puis 8,99 €.")]),
            false,
        ),
        ("<p>Vous avez 18 ans</p>".into(), json!([]), false),
        (
            "<p>Ce texte assez long pour ressembler à une mention parle seulement de 12 jours.</p>"
                .into(),
            json!([]),
            false,
        ),
        (
            format!("<p style='opacity:0'>{notice}</p>"),
            json!([""]),
            true,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let body = format!("<p>Jeu</p><p>0,00 €</p>{extra}");
        let (seen, _) = order(&lab, &format!("/l{i}/purchase"), "Jeu", &body).await;
        let seen = serde_json::to_value(seen).unwrap();
        assert_eq!(seen["notices"], notices, "{extra}");
        assert_eq!(
            seen["unknown"] == json!({}),
            explained,
            "{extra}: {}",
            seen["unknown"]
        );
    }
    lab.done().await;
}

/// The probe run on the real page is exactly the connector's script.
#[test]
fn probe_file_is_up_to_date() {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/probe-epic.js");
    let wanted = epic::diagnostic_js();
    if std::env::var_os("RAZZIA_PROBE").is_some() {
        std::fs::write(&file, &wanted).unwrap();
    }
    let found = std::fs::read_to_string(file).unwrap_or_default();
    assert!(
        found.replace("\r\n", "\n") == wanted,
        "run again with RAZZIA_PROBE=1"
    );
    assert!(!wanted.contains(".click("));
}

#[tokio::test(flavor = "multi_thread")]
async fn probe_follows_the_page_and_masks_everything() {
    let lab = Lab::new("probe");
    let late = "<script>setTimeout(() => document.querySelector('main').insertAdjacentHTML('afterbegin', '<p>Secret 57</p><p>moi42@exemple.test reste 8</p>'), 1500)</script>";
    let page = publish(
        "/probe/purchase",
        &format!("{}{late}", real_order("Bunnyhop", "")),
    );
    let page = lab
        .browser
        .open(&SITE, &lab.account, page, View::Hidden)
        .await
        .unwrap();
    let tab = Tab::new(page, &SITE, Duration::from_secs(15));
    let seen: Value = tab
        .fetch("probe", Value::Null, &epic::diagnostic_js())
        .await
        .unwrap();
    let states = seen["states"].as_array().unwrap();
    assert_eq!(states.len(), 2, "{seen:#}");
    assert_eq!(states[0]["state"]["unexplained"], json!([]));
    assert_eq!(states[1]["state"]["order"]["amounts"], json!(["0,00 €"]));
    let odd = &states[1]["state"]["unexplained"];
    assert_eq!(odd[0]["form"], json!("Xxxxxx 99"));
    assert_eq!(odd[0]["rule"], json!("text <p> number"));
    assert_eq!(odd[1]["form"], json!("<email> xxxxx 9"));
    let first = &states[0]["state"]["order"]["notices"][0];
    let fnv = super::epic::NOTICE
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
        });
    assert_eq!(first["fingerprint"], json!(format!("{fnv:016x}")));
    // Durations and the fingerprint are arbitrary numbers: only the rest can give a text away.
    let mut seen = seen.clone();
    seen["since"].take();
    for state in seen["states"].as_array_mut().unwrap() {
        state["ms"].take();
        for notice in state["state"]["order"]["notices"].as_array_mut().unwrap() {
            notice["fingerprint"].take();
        }
    }
    let told = seen.to_string();
    for secret in ["seudo", "42", "Secret", "57", "moi", "203", "a1b2"] {
        assert!(!told.contains(secret), "{secret}");
    }
    assert_eq!(value(&tab, CLICKS).await, json!(0));
    tab.close().await;
    lab.done().await;
}

/// The log names the source, the tag and the reason, without quoting anything from the page.
#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_says_where_and_why_without_quoting() {
    let lab = Lab::new("log");
    for (i, (extra, reason)) in [
        ("<p>Quelconque <b>12</b></p>", "text <p> number"),
        (
            "<p>Quelconque</p><p><i>Quelconque</i><i>12</i></p>",
            "text <p> name, several texts",
        ),
        ("<p>Aide</p><p>Paiement12</p>", "text <p> name, label"),
        ("<h2>Quelconque12</h2>", "text <h2> name, nearby currency"),
        ("<p>Dix Euros secrets</p>", "text <p> currency euros"),
        ("<p>Aide</p><p>TRY AGAIN</p>", "text <p> currency try"),
        ("<p>Aide</p><s>secret 9</s>", "struck text <s>"),
        (
            "<style>.a::after{content:'secret 9'}</style><i class=a></i>",
            "css ::after <i>",
        ),
        ("<input value='secret 9'>", "field <input>"),
        (
            "<details><summary>Voir</summary>secret 9</details>",
            "collapsed <details>",
        ),
        (
            "<img alt='secret €' width=9 height=9>",
            "alt attribute <img>",
        ),
        ("<canvas width=9 height=9></canvas>", "drawing <canvas>"),
        (
            "<x-secret style='display:block'>secret 9</x-secret>",
            "text <component> number",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let body = format!("<p>Jeu</p><p>0,00 €</p>{extra}");
        let (seen, _) = order(&lab, &format!("/j{i}/purchase"), "Jeu", &body).await;
        let seen = serde_json::to_value(seen).unwrap();
        assert_eq!(
            seen["unknown"][reason],
            json!(1),
            "{extra}: {}",
            seen["unknown"]
        );
        let told = seen["unknown"].to_string().to_lowercase();
        assert!(
            !told.contains("secret") && !told.contains("quelconque"),
            "{told}"
        );
    }
    lab.done().await;
}

/// A banner's "Tout accepter" is not a text to accept: the former is retried, the latter is not.
#[tokio::test(flavor = "multi_thread")]
async fn cookie_buttons_and_terms_are_counted_apart() {
    let lab = Lab::new("buttons");
    let banner = |attribute: &str| format!("<div {attribute}><button>Tout accepter</button></div>");
    for (i, (extra, cookies, asks)) in [
        (banner("id=onetrust-banner-sdk"), 1, 0),
        (banner("class=CookieBanner"), 1, 0),
        (banner("class=conditions"), 0, 1),
        (String::new(), 0, 0),
    ]
    .into_iter()
    .enumerate()
    {
        let body = format!("<p>Jeu</p><p>0,00 €</p>{extra}");
        let (seen, _) = order(&lab, &format!("/b{i}/purchase"), "Jeu", &body).await;
        let seen = serde_json::to_value(seen).unwrap();
        assert_eq!(
            (&seen["cookies"], &seen["asks"]),
            (&json!(cookies), &json!(asks)),
            "{extra}"
        );
    }
    lab.done().await;
}

/// Reading a closed component adds then removes an element: the page must stay intact.
#[tokio::test(flavor = "multi_thread")]
async fn reading_an_order_leaves_the_page_untouched() {
    let lab = Lab::new("intact");
    let body = format!(
        "<p>Jeu</p><p>0,00 €</p><div style='height:9px'></div><section style='height:9px'></section>{FINAL}"
    );
    let tab = lab.tab(publish("/intact/purchase", &body)).await;
    let html = "return document.documentElement.outerHTML;";
    let before = value(&tab, html).await;
    value_with(&tab, &order_args("Jeu"), epic::ORDER_JS).await;
    assert_eq!(value(&tab, html).await, before);
    tab.close().await;
    lab.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn titles_that_look_private_are_still_found() {
    let lab = Lab::new("titles");
    for (i, title) in [
        "Wildcard",
        "Card Shark",
        "Discarded",
        "Cartel Tycoon",
        "Monument Valley 3",
        "Euro Truck Simulator 2",
        "Euro",
    ]
    .iter()
    .enumerate()
    {
        let body = format!(
            "<p>Joueur123</p><h1>{title}</h1><img alt='{title}' width=9 height=9><p>0,00 €</p>"
        );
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
    // A title that looks like an amount proves nothing any more.
    for (i, (title, body)) in [
        ("1999", "<p>1999</p><p>0,00 €</p><p>Total</p><p>1999</p>"),
        ("1999", "<p>1999</p><p>8,99 €</p><p>0,00 €</p>"),
        ("Jeu 8,99", "<p>Jeu 8,99</p><p>0,00 €</p>"),
        ("12 EUR", "<p>12 EUR</p><p>0,00 €</p>"),
        ("12euros", "<p>12euros</p><p>0,00 €</p>"),
        ("Pack EUR8", "<p>Pack EUR8</p><p>0,00 €</p>"),
        (
            "Euro Truck Simulator 2",
            "<p>Euro Truck Simulator 2 : 8</p><p>Euro Truck Simulator 2</p><p>0,00 €</p>",
        ),
        (
            "Euro Truck Simulator 2",
            "<p>Euro Truck Simulator 2</p><p>0,00 €</p><p>Total</p><p>Euro Truck Simulator 2</p>",
        ),
        ("100 $", "<p>100 $</p><p>0,00 €</p>"),
        ("1999", "<p>1999</p><p>8,99 zł</p>"),
    ]
    .iter()
    .enumerate()
    {
        let (_, total) = order(&lab, &format!("/v{i}/purchase"), title, body).await;
        assert!(!total.as_deref().is_some_and(is_exactly_zero), "{body}");
    }
    lab.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_epic_click_happens_once_and_only_on_the_same_order() {
    let lab = Lab::new("epic-click");
    let page = publish(
        "/clic/purchase?offers=1-aaaa-bbbb",
        &format!(
            "<p>Jeu</p><p id=prix>0,00 €</p><p id=mention>{}</p><p>{FINAL}</p>",
            super::epic::NOTICE
        ),
    );
    let changes = [
        "prix.textContent = '8,99 €'",
        "document.body.append(document.createElement('iframe'))",
        "document.body.insertAdjacentHTML('beforeend', '<input type=checkbox>')",
        "document.body.insertAdjacentHTML('beforeend', '<button>Tout accepter</button>')",
        "document.querySelector('button').disabled = true",
        "history.replaceState(null, '', '?offers=1-aaaa-cccc')",
        "mention.textContent = mention.textContent.replace('18', '16')",
        "mention.remove()",
        "document.documentElement.lang = 'de'",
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
    tab.read("trial", args.clone(), js, |_: &Value| true)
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
    let lab = Lab::new("waiver");
    let known = waiver(super::epic::BODY, ACCEPT);
    let cookies = format!("{COOKIES}</div>");
    for (i, (body, expected)) in [
        (known.clone(), true),
        // A cookie banner shown at the same time does not count.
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
            // The dialog changes before the acceptance: no click.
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
        json!({ "dialog": null, "windows": 0 })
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
        let out = super::epic::epic(&SITE).clear_cookies(&tab).await;
        assert_eq!(out.is_ok(), cleared, "{body}");
        assert_eq!(value(&tab, CLICKS).await, json!(0), "accepted: {body}");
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
    let lab = Lab::new("gog-click");
    let page = publish("/gog", &giveaway(""));
    for change in [
        "document.querySelector('[selenium-id=giveawayHeader]').textContent = 'Giveaway: Claim Other'",
        "document.querySelector('a').href = 'https://www.gog.com/en/game/other'",
        "document.querySelector('button').textContent = 'Buy now'",
        "document.querySelector('button').disabled = true",
        "document.documentElement.lang = 'de'",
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
        .tab(publish("/gog-cart", &giveaway("<a href='/en/cart'>x</a>")))
        .await;
    assert_eq!(value(&cart, gog::BANNER_JS).await["payment"], json!(true));
    cart.close().await;
    lab.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unticking_only_touches_a_ticked_known_box() {
    let lab = Lab::new("boxes");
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
    let tab = lab.tab(publish("/boxes", &body)).await;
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

/// Local server foreign to the store: records each request it receives.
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
    assert_eq!(windows("/nav-"), [false], "hidden window");

    let blocked = [
        format!("http://127.0.0.1:{port}/x"),
        "https://other.localhost/x".into(),
        "https://fixture.localhost/en/cart/x".into(),
        "https://fixture.localhost/checkout".into(),
    ];
    publish("/en/cart/x", "cart");
    publish("/checkout", "payment");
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
    // No other window, even to an allowed page.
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
        "window destroyed before returning"
    );
    lab.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_downloaded() {
    let lab = Lab::new("download");
    let name = format!("razzia-test-{}.txt", std::process::id());
    let target = app().path().download_dir().unwrap().join(&name);
    let link = format!("<a download='{name}'>x</a>");
    let tab = lab.tab(publish("/file", &link)).await;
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
    let lab = Lab::new("closing");
    let page = publish("/closing", "x");
    let open = lab.browser.open(&SITE, &lab.account, page, View::Hidden);
    let mut page = open.await.unwrap();
    page.close().await;
    // `page` still exists: `close` did destroy the window, not the drop.
    let gone = tokio::time::timeout(Duration::from_millis(50), page.closed()).await;
    assert!(gone.is_ok());
    assert!(windows("/closing").is_empty());
    drop(page);
    lab.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_abandoned_window_is_destroyed() {
    let lab = Lab::new("abandoned");
    let tab = lab.tab(publish("/abandoned", "x")).await;
    assert_eq!(windows("/abandoned").len(), 1);
    drop(tab);
    wait(1000).await;
    assert!(windows("/abandoned").is_empty());
    lab.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn erasing_a_profile_forgets_the_session() {
    let lab = Lab::new("erasing");
    let page = publish("/session", "x");
    let tab = lab.tab(page.clone()).await;
    value(&tab, "localStorage.session = 'yes'; return 1;").await;
    tab.close().await;
    let tab = lab.tab(page.clone()).await;
    let kept = value(&tab, "return localStorage.session ?? 'nothing';").await;
    assert_eq!(kept, json!("yes"), "the profile is persistent");
    tab.close().await;

    assert!(lab.profile().exists());
    lab.browser.erase(&SITE, &lab.account).await.unwrap();
    wait(1500).await;
    assert!(!lab.profile().exists());
    let tab = lab.tab(page).await;
    let kept = value(&tab, "return localStorage.session ?? 'nothing';").await;
    assert_eq!(kept, json!("nothing"));
    tab.close().await;
    lab.done().await;
}

/// A cancelled navigation used to reach the server anyway, cookies included.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_request_never_reaches_the_server() {
    let lab = Lab::new("requests");
    let (port, hits) = stranger();
    let base = format!("http://127.0.0.1:{port}/refused");
    // The server answers and does record what it receives.
    let probe = std::net::TcpStream::connect(("127.0.0.1", port));
    probe
        .unwrap()
        .write_all(b"GET /refused-control HTTP/1.1\r\n\r\n")
        .unwrap();
    wait(300).await;
    let mine = || {
        let hits = hits.lock().unwrap();
        hits.iter()
            .filter(|h| h.contains("/refused"))
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(mine(), ["GET /refused-control HTTP/1.1"]);

    let tab = lab.tab(publish("/requests", "<p>x</p>")).await;
    for js in [
        format!("location.href = '{base}-navigation'"),
        format!(
            "const f = document.createElement('form'); f.method = 'post'; f.action = '{base}-form'; document.body.append(f); f.submit()"
        ),
        format!(
            "const i = document.createElement('iframe'); i.src = '{base}-frame'; document.body.append(i)"
        ),
        format!(
            "const i = document.createElement('iframe'); i.srcdoc = `<iframe src='{base}-nested'></iframe><img src='{base}-image'>`; document.body.append(i)"
        ),
        format!("fetch('{base}-fetch', {{ mode: 'no-cors' }}).catch(() => 0)"),
        format!(
            "new Worker(URL.createObjectURL(new Blob([`fetch('{base}-worker', {{ mode: 'no-cors' }})`])))"
        ),
        format!("window.open('{base}-window')"),
    ] {
        value(&tab, &format!("{js}; return 1;")).await;
        wait(400).await;
    }
    wait(1000).await;
    assert_eq!(mine(), ["GET /refused-control HTTP/1.1"]);
    assert_eq!(
        value(&tab, "return location.pathname;").await,
        json!("/requests")
    );
    tab.close().await;
    lab.done().await;
}

const STATUS: &str = "
    const at = async u => (await fetch(u)).status;
    const frame = await new Promise(done => {
        const i = document.createElement('iframe');
        i.onload = () => done(i.contentDocument?.body?.innerText ?? '');
        i.src = '/cart/frame'; document.body.append(i);
    });
    return { free: await at('/free'), cart: await at('/cart/x'), upper: await at('/en/CheckOut'), frame };";

/// On the store's host, only the cart and the payment are cut off, including in a page opened by a
/// link. Nothing survives closing, the handler included.
#[tokio::test(flavor = "multi_thread")]
async fn cart_requests_are_cut_and_everything_is_released_on_close() {
    let lab = Lab::new("cart");
    for path in ["/free", "/cart/x", "/cart/frame", "/en/CheckOut"] {
        publish(path, "served");
    }
    let page = publish("/cart-a", "<p>a</p>");
    publish("/cart-b", "<p>b</p>");
    let expected = json!({ "free": 200, "cart": 403, "upper": 403, "frame": "" });
    let tab = lab.tab_in(View::AsUser, page).await;
    let seen: Value = tab.fetch("trial", Value::Null, STATUS).await.unwrap();
    assert_eq!(seen, expected);

    // A "new window" link replaces the page, if it is allowed.
    value(&tab, "window.open('/cart/x'); return 1;").await;
    wait(800).await;
    assert_eq!(
        value(&tab, "return location.pathname;").await,
        json!("/cart-a")
    );
    value(&tab, "window.open('/cart-b'); return 1;").await;
    wait(1200).await;
    assert_eq!(
        value(&tab, "return location.pathname;").await,
        json!("/cart-b")
    );
    assert_eq!(windows("/cart-"), [false], "a single window, hidden");
    let seen: Value = tab.fetch("trial", Value::Null, STATUS).await.unwrap();
    assert_eq!(seen, expected, "page opened by a link");

    assert!(lab.alive() > 0);
    tab.close().await;
    wait(1000).await;
    assert!(windows("/cart-").is_empty());
    assert_eq!(lab.alive(), 0);
    lab.done().await;
}

/// Everything a page can send without going through a document.
#[tokio::test(flavor = "multi_thread")]
async fn background_requests_are_refused_too() {
    let lab = Lab::new("resources");
    let (port, hits) = stranger();
    let b = format!("http://127.0.0.1:{port}/fond");
    let tab = lab.tab(publish("/resources", "<p>x</p>")).await;
    for js in [
        format!("navigator.sendBeacon('{b}-beacon', 'x')"),
        format!("new EventSource('{b}-sse')"),
        format!(
            "document.head.insertAdjacentHTML('beforeend', `<link rel=prefetch href='{b}-prefetch'><link rel=stylesheet href='{b}-css'><link rel=preload as=image href='{b}-preload'>`)"
        ),
        format!(
            "const a = document.createElement('a'); a.href = '#z'; a.ping = '{b}-ping'; document.body.append(a); a.click()"
        ),
        format!(
            "new SharedWorker(URL.createObjectURL(new Blob([`fetch('{b}-shared', {{ mode: 'no-cors' }})`])))"
        ),
        format!(
            "document.body.insertAdjacentHTML('beforeend', `<object data='{b}-object'></object><embed src='{b}-embed'><video src='{b}-video'></video><script src='{b}-script'></script>`)"
        ),
        format!("fetch('{b}-keepalive', {{ mode: 'no-cors', keepalive: true }}).catch(() => 0)"),
        format!("const x = new XMLHttpRequest(); x.open('POST', '{b}-xhr'); x.send('x')"),
    ] {
        value(&tab, &format!("{js}; return 1;")).await;
        wait(250).await;
    }
    wait(1000).await;
    let seen: Vec<_> = hits
        .lock()
        .unwrap()
        .iter()
        .filter(|h| h.contains("/background"))
        .cloned()
        .collect();
    assert!(seen.is_empty(), "{seen:?}");
    tab.close().await;
    lab.done().await;
}

/// A refused navigation stays refused when its address carries a fragment, which the server never
/// sees.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_address_is_recognised_without_its_fragment() {
    let lab = Lab::new("fragment");
    let tab = lab.tab(publish("/fragment", "<p>x</p>")).await;
    // Foreign host over https: only the list of refused navigations can stop it.
    let status = |u: &str| {
        format!(
            "return (await fetch('{u}', {{ mode: 'no-cors' }}).then(r => r.type, () => 'failure'));"
        )
    };
    let target = "https://other.localhost/page?x=1";
    let before: String = tab
        .fetch("trial", Value::Null, &status(target))
        .await
        .unwrap();
    assert_eq!(before, "failure", "this host does not exist");
    value(
        &tab,
        &format!("location.href = '{target}#anchor'; return 1;"),
    )
    .await;
    wait(800).await;
    // The 403 answer comes from the filter, not from the network.
    let after: String = tab
        .fetch("trial", Value::Null, &status(target))
        .await
        .unwrap();
    assert_eq!(after, "opaque");
    tab.close().await;
    lab.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_window_without_its_filter_never_opens() {
    let lab = Lab::new("fault-install");
    FAULTS.lock().unwrap().insert(lab.profile(), Fault::Install);
    let page = publish("/fault-install", "x");
    let out = lab
        .browser
        .open(&SITE, &lab.account, page, View::Hidden)
        .await;
    assert!(matches!(out.err(), Some(StoreError::Internal(_))));
    wait(1000).await;
    assert!(windows("/fault-install").is_empty());
    assert_eq!(lab.alive(), 0, "empty window left open");
    lab.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_that_cannot_be_answered_closes_the_window() {
    let lab = Lab::new("fault-refusal");
    FAULTS.lock().unwrap().insert(lab.profile(), Fault::Refusal);
    let page = publish("/fault-refusal", "x");
    let open = lab.browser.open(&SITE, &lab.account, page, View::Hidden);
    let page = open.await.unwrap();
    page.eval("fetch('/cart/x'); 1".into()).await;
    let gone = tokio::time::timeout(Duration::from_secs(3), page.closed()).await;
    assert!(gone.is_ok());
    assert!(windows("/fault-refusal").is_empty());
    drop(page);
    lab.done().await;
}

// --- Whole Epic path, on local pages that count gestures ---

/// Only the declaration changes: every text stays in French, so that only the language check can
/// stop the path.
#[derive(Clone, Copy, PartialEq)]
enum Speaks {
    French,
    /// German, unless the address asks for French.
    FrenchWhenAsked,
    /// The product page is in French, the order stays in German.
    GermanOrder,
}

struct Path {
    name: &'static str,
    speaks: Speaks,
    /// Added to the order page.
    extra: &'static str,
    /// Delay before the waiver, or none.
    waiver_after: Option<u32>,
    /// How long the page freezes right after each acceptance, in milliseconds.
    freeze: u32,
    dry_run: bool,
}

/// Returns the outcome, then the clicks and acceptances counted by the page.
async fn walk(path: Path) -> (Result<ClaimOutcome, StoreError>, u64, u64) {
    walk_as(path, super::epic::epic(&SITE)).await
}

async fn walk_as(path: Path, epic: epic::Epic) -> (Result<ClaimOutcome, StoreError>, u64, u64) {
    let lab = Lab::new(path.name);
    // References made of letters and digits only, unique per test.
    let id = path.name.replace('-', "");
    let slug = format!("game-{}", path.name);
    let product = json!({
        "pageContent": { "title": "Jeu", "offerType": "BASE_GAME", "sandboxId": "aaaa", "offerId": id },
        "purchase": { "timeline": [{
            "type": "AVAILABLE", "purchaseStateEffectiveDate": "2026-01-01T00:00:00Z",
            "offer": { "sandboxId": "aaaa", "offerId": id },
            "price": { "type": "CLAIM", "rawPrice": 0, "currencyCode": "EUR", "currencyDecimals": 2 },
            "discount": { "originalPriceDisplay": "13,49 €", "discountEndDate": super::later().to_rfc3339() },
        }] },
    });
    let page = format!(
        "<egs-navigation isloggedin=true></egs-navigation><main><button class=sidebarBuyButton>Obtenir</button></main>
         <script>window.__reactRouterDataRouter = {{ state: {{ loaderData: {{ root: {{ isAuthenticated: true }}, 'routes/pdp/pdp': {{ productPage: {product} }} }} }} }};</script>"
    );
    if path.speaks == Speaks::FrenchWhenAsked {
        publish(&format!("/p/{slug}"), &page);
        let german = format!("{page}<script>document.documentElement.lang = 'de'</script>");
        publish(&format!("/fr/p/{slug}"), &german);
    } else {
        publish(&format!("/fr/p/{slug}"), &page);
    }
    let texts =
        json!({ "eu.waiver.title": super::epic::TITLE, "eu.waiver.content": super::epic::BODY });
    let window = waiver(
        super::epic::BODY,
        "<button>Annuler</button><button id=ok>J'accepte</button>",
    );
    let freeze = path.freeze;
    let show = path.waiver_after.map_or(String::new(), |delay| format!(
        "setTimeout(() => {{ document.body.insertAdjacentHTML('beforeend', `{window}`);
         ok.onclick = () => {{ localStorage.accepts = Number(localStorage.accepts ?? 0) + 1; const end = Date.now() + {freeze}; while (Date.now() < end); document.body.textContent = 'Merci'; }}; }}, {delay});"
    ));
    // Like the real anonymous page: the language is only declared by the data.
    let order = |lang| {
        format!(
        "<!doctype html><html><meta charset=utf-8><body><p>Jeu</p><p>0,00 €</p>{}<p><button id=f>Ajouter à la bibliothèque</button></p><p>{}</p>
         <script type=application/json>{texts}</script>
         <script>window.EGStoreCtx = {{\"localizationData\":{{\"locale\":\"{lang}\"}}}};</script>
         <script>f.onclick = () => {{ localStorage.clicks = Number(localStorage.clicks ?? 0) + 1; f.disabled = true; {show} }};</script></body>",
        path.extra,
        linked_notice(),
    )
    };
    let key = format!("/purchase?offers=1-aaaa-{id}");
    let (first, asked) = match path.speaks {
        Speaks::French => ("fr", "fr"),
        Speaks::FrenchWhenAsked => ("de", "fr"),
        Speaks::GermanOrder => ("de", "de"),
    };
    {
        let mut pages = PAGES.lock().unwrap();
        let pages = pages.get_or_insert_default();
        pages.insert(format!("{key}&lang=fr"), order(asked));
        pages.insert(key, order(first));
    }

    let mut game = super::offer(StoreId::Epic, &slug);
    game.claim_ref = Some(format!("aaaa-{id}"));
    let guard = TestGuard {
        dry_run: path.dry_run,
        ..TestGuard::default()
    };
    *guard.offer.lock().unwrap() = Some(game.clone());
    let browser = std::sync::Arc::new(Webviews::new(app(), lab.root.clone()));
    let shop = Shop::new(browser, epic);
    let out = shop.claim(&lab.account, &game, &guard).await;

    let tab = lab.tab(publish("/tally", "x")).await;
    let seen = value(
        &tab,
        "return [Number(localStorage.clicks ?? 0), Number(localStorage.accepts ?? 0)];",
    )
    .await;
    tab.close().await;
    lab.done().await;
    (out, seen[0].as_u64().unwrap(), seen[1].as_u64().unwrap())
}

const CLICKED: Result<ClaimOutcome, StoreError> = Ok(ClaimOutcome::Clicked);

#[tokio::test(flavor = "multi_thread")]
async fn the_whole_epic_path_clicks_and_accepts_once() {
    let path = Path {
        name: "path",
        speaks: Speaks::French,
        extra: "",
        waiver_after: Some(1500),
        freeze: 0,
        dry_run: false,
    };
    assert_eq!(walk(path).await, (CLICKED, 1, 1));
}

/// "merci" inside "commerciales", then a real message already shown before the click.
#[tokio::test(flavor = "multi_thread")]
async fn no_word_on_the_page_shortens_the_wait_for_the_waiver() {
    let extra = "<p>Conditions commerciales</p><p>Merci pour votre confiance</p><p>Merci !</p>
        <script>addEventListener('click', () => document.body.insertAdjacentHTML('beforeend', '<p>Offres commerciales</p>'))</script>";
    let path = Path {
        name: "waiting",
        speaks: Speaks::French,
        extra,
        waiver_after: Some(2500),
        freeze: 0,
        dry_run: false,
    };
    assert_eq!(walk(path).await, (CLICKED, 1, 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_whole_path_never_clicks_on_a_due_amount_or_in_simulation() {
    let extra = "<p><span>Sous-total</span><span>12 €</span></p>";
    let path = Path {
        name: "due",
        speaks: Speaks::French,
        extra,
        waiver_after: Some(500),
        freeze: 0,
        dry_run: false,
    };
    let unreadable = Refusal::NotFree(razzia_contracts::offer::FailureReason::TotalUnreadable);
    assert_eq!(
        walk(path).await,
        (Ok(ClaimOutcome::Stopped(unreadable)), 0, 0)
    );
    let path = Path {
        name: "dry-run",
        speaks: Speaks::French,
        extra: "",
        waiver_after: Some(500),
        freeze: 0,
        dry_run: true,
    };
    assert_eq!(
        walk(path).await,
        (Ok(ClaimOutcome::Stopped(Refusal::DryRun)), 0, 0)
    );
}

/// Without a waiver, the connector waits until the deadline, then lets `owns` conclude.
#[tokio::test(flavor = "multi_thread")]
async fn without_a_waiver_the_wait_goes_to_its_end() {
    let start = std::time::Instant::now();
    let path = Path {
        name: "without",
        speaks: Speaks::French,
        extra: "",
        waiver_after: None,
        freeze: 0,
        dry_run: false,
    };
    assert_eq!(walk(path).await, (CLICKED, 1, 0));
    assert!(start.elapsed() > Duration::from_secs(12));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_foreign_store_is_read_in_french_or_not_at_all() {
    let path = Path {
        name: "foreign",
        speaks: Speaks::FrenchWhenAsked,
        extra: "",
        waiver_after: Some(500),
        freeze: 0,
        dry_run: false,
    };
    assert_eq!(walk(path).await, (CLICKED, 1, 1));
    let path = Path {
        name: "german",
        speaks: Speaks::GermanOrder,
        extra: "",
        waiver_after: Some(500),
        freeze: 0,
        dry_run: false,
    };
    let what = "Epic order language, French expected";
    assert_eq!(
        walk(path).await,
        (Err(StoreError::StoreChanged { what }), 0, 0)
    );
}

// --- Whole Steam path, in the format of the public pages, with invented references ---

static STEAM: Site = Site {
    host: "fixture.localhost",
    allowed: &["fixture.localhost"],
    ..crate::steam::SITE
};

/// Free box, whose content `edit` changes. The page's other two boxes are paid.
fn steam_page(app: &str, edit: impl Fn(String) -> String) -> String {
    let sub = format!("{app}7");
    let form = format!(
        "<div class=game_area_purchase_game><form name=add_to_cart_{sub} action='https://fixture.localhost/freelicense/addfreelicense/' method=POST>
          <input type=hidden name=navdata_appid value={app}><input type=hidden name=action value=add_to_cart><input type=hidden name=subid value={sub}></form>
         <h2 class=title>Obtenir DLC 2 EUR inventé</h2><p>Obtenez-le avant le 4 janv. 2027 à 10h00 pour le garder gratuitement. <span class=tooltip>(?)</span></p>
         <div class=discount_block><div class=discount_pct>-100%</div><div class=discount_prices><div class=discount_original_price>5,99€</div><div class=discount_final_price>0,--€</div></div></div>
         <div class=btn_addtocart><a role=button href='javascript:addToCart( {sub});'><span>Ajouter au compte</span></a></div></div>"
    );
    format!(
        "<!doctype html><html lang=fr><meta charset=utf-8><body><div data-userinfo='{{\"logged_in\":true}}'></div>
         <script>window.g_AccountID = 1; function addToCart(id) {{ localStorage.clicks = Number(localStorage.clicks ?? 0) + 1; localStorage.packageId = id; location.href = '/freelicense/addfreelicense/'; }}</script>
         <div class=game_area_dlc_bubble>Ce contenu nécessite le jeu de base</div>{}
         <div class=game_area_purchase_game><form action='https://fixture.localhost/cart/' method=POST><input type=hidden name=subid value=1></form><div class=game_purchase_price>19,99€</div><a href='javascript:addToCart( 1);'>Ajouter au panier</a></div></body>",
        edit(form)
    )
}

/// Returns the outcome, then the number of clicks and the package requested, recorded by the page.
async fn steam_walk(
    app: &str,
    dry_run: bool,
    edit: impl Fn(String) -> String,
) -> (Result<ClaimOutcome, StoreError>, Value) {
    let lab = Lab::new(&format!("steam-{app}"));
    {
        let mut pages = PAGES.lock().unwrap();
        let pages = pages.get_or_insert_default();
        pages.insert(format!("/app/{app}/"), steam_page(app, edit));
        // The answer depends on the product: the address is the same for all of them.
        let answer = "<body></body><script>if (String(localStorage.packageId).startsWith('9016')) document.body.innerHTML = '<div id=error_box><span class=error>Un problème est survenu lors de l\\'ajout de ce produit à votre compte Steam.</span></div>';</script>";
        pages.insert("/freelicense/addfreelicense/".into(), answer.into());
        let owned = r#"{ "rgOwnedApps": [1, 2], "rgOwnedPackages": [3] }"#;
        pages.insert("/dynamicstore/userdata/".into(), owned.into());
    }
    let mut game = super::offer(StoreId::Steam, app);
    game.claim_ref = Some(format!("{app}7"));
    let guard = TestGuard {
        dry_run,
        ..TestGuard::default()
    };
    *guard.offer.lock().unwrap() = Some(game.clone());
    let browser = std::sync::Arc::new(Webviews::new(app_handle(), lab.root.clone()));
    let shop = Shop::new(browser, crate::steam::Steam { site: &STEAM });
    let out = shop.claim(&lab.account, &game, &guard).await;
    let url = publish(&format!("/tally-{app}"), "x");
    let page = lab
        .browser
        .open(&STEAM, &lab.account, url, View::Hidden)
        .await;
    let tab = Tab::new(page.unwrap(), &STEAM, PATIENCE);
    let seen = value(
        &tab,
        "return [localStorage.clicks ?? '0', localStorage.packageId ?? null];",
    )
    .await;
    tab.close().await;
    let _ = lab.browser.erase(&STEAM, &lab.account).await;
    lab.done().await;
    (out, seen)
}

fn app_handle() -> AppHandle {
    app()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_whole_steam_path_clicks_the_free_licence_once() {
    let (out, seen) = steam_walk("9001", false, |form| form).await;
    assert_eq!((out, seen), (CLICKED, json!(["1", "90017"])));
    let (out, seen) = steam_walk("9002", true, |form| form).await;
    let dry = Ok(ClaimOutcome::Stopped(Refusal::DryRun));
    assert_eq!((out, seen), (dry, json!(["0", null])));
    let (out, seen) = steam_walk("9016", false, |form| form).await;
    let refused = StoreError::Action(razzia_contracts::offer::ActionReason::StoreRefused);
    assert_eq!((out, seen), (Err(refused), json!(["1", "90167"])));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_steam_box_with_anything_unexpected_is_never_clicked() {
    let swap = |from: &'static str, to: &'static str| {
        move |form: String| {
            assert!(form.contains(from), "{from}");
            form.replace(from, to)
        }
    };
    let none = || json!(["0", null]);
    let unreadable = Refusal::NotFree(razzia_contracts::offer::FailureReason::TotalUnreadable);
    let not_zero = Refusal::NotFree(razzia_contracts::offer::FailureReason::TotalNotZero);
    // A second amount in the box, then a price due.
    let (out, seen) = steam_walk(
        "9003",
        false,
        swap("pour le garder", "puis 3,99€ par mois pour le garder"),
    )
    .await;
    assert_eq!((out, seen), (Ok(ClaimOutcome::Stopped(unreadable)), none()));
    let (out, seen) = steam_walk("9004", false, swap("0,--€", "0,99€")).await;
    assert_eq!((out, seen), (Ok(ClaimOutcome::Stopped(not_zero)), none()));
    // The currency in letters, then a recurring payment, then an original price without an amount.
    for (app, from, to) in [
        ("9011", "pour le garder", "puis 5Euros pour le garder"),
        ("9012", "pour le garder", "puis 5 eur pour le garder"),
        ("9013", "pour le garder", "et par mois pour le garder"),
        ("9014", "5,99€", "Prix"),
    ] {
        let unreadable = Refusal::NotFree(razzia_contracts::offer::FailureReason::TotalUnreadable);
        let (out, seen) = steam_walk(app, false, swap(from, to)).await;
        assert_eq!(
            (out, seen),
            (Ok(ClaimOutcome::Stopped(unreadable)), none()),
            "{to}"
        );
    }
    let owned = "<div class=game_area_already_owned>Déjà dans la bibliothèque</div><h2";
    let (out, seen) = steam_walk("9015", false, swap("<h2", owned)).await;
    assert!(
        matches!(out, Err(StoreError::StoreChanged { .. })),
        "{out:?}"
    );
    assert_eq!(seen, none());
    // A checkbox, then a second button, then a cart form.
    let (out, seen) = steam_walk("9005", false, swap("<h2", "<input type=checkbox><h2")).await;
    let terms = StoreError::Action(razzia_contracts::offer::ActionReason::AcceptTerms);
    assert_eq!((out, seen), (Err(terms), none()));
    let (out, seen) = steam_walk(
        "9006",
        false,
        swap("</a></div>", "</a><a href='#'>Acheter</a></div>"),
    )
    .await;
    assert!(matches!(out, Err(StoreError::StoreChanged { .. })));
    assert_eq!(seen, none());
    let (out, seen) = steam_walk("9007", false, swap("freelicense/addfreelicense", "cart")).await;
    assert!(matches!(out, Err(StoreError::StoreChanged { .. })));
    assert_eq!(seen, none());
}

/// The page changes between the proof and the click.
#[tokio::test(flavor = "multi_thread")]
async fn the_steam_click_checks_the_box_again() {
    use crate::steam::{CLICK_JS, ORDER_JS};
    let lab = Lab::new("steam-click");
    PAGES
        .lock()
        .unwrap()
        .get_or_insert_default()
        .insert("/app/9010/".into(), steam_page("9010", |form| form));
    for (change, clicks) in [
        (
            "document.querySelector('.discount_final_price').textContent = '0,99€'",
            false,
        ),
        ("document.querySelector('form').action = '/cart/'", false),
        ("document.querySelector('form').name = 'x'", false),
        (
            "document.querySelector('form').before(Object.assign(document.createElement('form'), { name: 'add_to_cart_90107' }))",
            false,
        ),
        (
            "document.querySelector('.btn_addtocart span').textContent = 'Acheter'",
            false,
        ),
        (
            "document.querySelector('.btn_addtocart a').href = 'javascript:addToCart( 1);'",
            false,
        ),
        ("document.documentElement.lang = 'de'", false),
        ("0", true),
    ] {
        let tab = lab.tab(url("/app/9010/")).await;
        let mut args = json!({ "sub": "90107" });
        args["order"] = value_with(&tab, &args, ORDER_JS).await;
        value(
            &tab,
            &format!("window.addToCart = () => {{ window.clicks = 1; }}; {change}; return 1;"),
        )
        .await;
        let out = tab
            .final_click(args, CLICK_JS, FinalClickPermit::after_commit())
            .await;
        assert_eq!(out.is_ok(), clicks, "{change}");
        wait(200).await;
        assert_eq!(
            value(&tab, "return window.clicks === 1;").await,
            json!(clicks),
            "{change}"
        );
        tab.close().await;
    }
    lab.done().await;
}

/// Only the answer for this product leaves the page.
#[tokio::test(flavor = "multi_thread")]
async fn steam_ownership_matches_the_product_or_its_package() {
    let lab = Lab::new("steam-ownership");
    PAGES.lock().unwrap().get_or_insert_default().insert(
        "/dynamicstore/userdata/".into(),
        r#"{ "rgOwnedApps": [1, 2], "rgOwnedPackages": [3] }"#.into(),
    );
    let tab = lab.tab(publish("/ownership", "x")).await;
    for (app, sub, owned) in [
        ("1", json!("9"), true),
        ("9", json!("3"), true),
        ("9", json!(null), false),
        ("3", json!("1"), false),
        ("12", json!("33"), false),
    ] {
        let args = json!({ "app": app, "sub": sub });
        let r: Value = tab
            .fetch("ownership", args, crate::steam::OWNED_JS)
            .await
            .unwrap();
        assert_eq!(r, json!({ "status": 200, "owned": owned }), "{app} {sub}");
    }
    tab.close().await;
    lab.done().await;
}

/// On a slow machine, the answer to the click on "J'accepte" comes too late. The click did happen:
/// do not tell users they still have a text to accept.
#[tokio::test(flavor = "multi_thread")]
async fn an_acceptance_whose_answer_is_lost_still_counts() {
    let path = Path {
        name: "frozen",
        speaks: Speaks::French,
        extra: "",
        waiver_after: Some(500),
        freeze: 7000,
        dry_run: false,
    };
    assert_eq!(walk(path).await, (CLICKED, 1, 1));
}

/// The dialog is drawn piece by piece: the button first, the text afterwards.
#[tokio::test(flavor = "multi_thread")]
async fn a_waiver_drawn_in_pieces_is_read_once_complete() {
    let extra = "<script>new MutationObserver((_, watch) => {
            const text = document.querySelector('[role=dialog] p');
            if (!text) return;
            watch.disconnect();
            const whole = text.textContent; text.textContent = 'Chargement';
            setTimeout(() => { text.textContent = whole; }, 3000);
        }).observe(document.body, { childList: true, subtree: true });</script>";
    let path = Path {
        name: "pieces",
        speaks: Speaks::French,
        extra,
        waiver_after: Some(500),
        freeze: 0,
        dry_run: false,
    };
    assert_eq!(walk(path).await, (CLICKED, 1, 1));
}

/// To understand a login that fails: the domain and the path, only once, and only in a window where
/// the user acts.
#[tokio::test(flavor = "multi_thread")]
async fn a_blocked_address_is_told_only_in_a_user_window() {
    let lab = Lab::new("blocked");
    let page = publish("/blocked", "<p>x</p>");
    for (view, path) in [
        (View::AsUser, "checkout/seen"),
        (View::Hidden, "checkout/hidden"),
    ] {
        let tab = lab.tab_in(view, page.clone()).await;
        let js = format!(
            "for (const n of [1, 2]) fetch('/{path}?token=secret' + n).catch(() => 0); return 1;"
        );
        value(&tab, &js).await;
        wait(800).await;
        tab.close().await;
    }
    let told = crate::webview::TOLD.lock().unwrap().clone();
    let mine: Vec<_> = told.iter().filter(|t| t.contains("/checkout/")).collect();
    assert_eq!(mine, ["https://fixture.localhost/checkout/seen"]);
    lab.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_profile_exists_only_once_it_was_used() {
    let lab = Lab::new("known");
    assert_eq!(lab.browser.knows(&SITE, &lab.account), Ok(false));
    lab.tab(publish("/known", "x")).await.close().await;
    assert_eq!(lab.browser.knows(&SITE, &lab.account), Ok(true));
    assert!(lab.browser.knows(&SITE, &AccountId("../x".into())).is_err());
    lab.browser.erase(&SITE, &lab.account).await.unwrap();
    assert_eq!(lab.browser.knows(&SITE, &lab.account), Ok(false));
    lab.done().await;
}

/// The error block comes from Steam's public page, opened without an account or a product.
#[tokio::test(flavor = "multi_thread")]
async fn a_steam_refusal_is_recognised_without_quoting_it() {
    use crate::steam::ANSWER_JS;
    let lab = Lab::new("steam-answer");
    let error = |said: &str| {
        format!(
            "<h2 class=pageheader>Oups !</h2><div id=error_box>Une erreur est survenue lors du traitement de votre requête<br><br><span class=error>{said}</span></div>"
        )
    };
    for (n, (body, refused, hint)) in [
        // Real refusal, as the user saw it.
        (
            error("Un problème est survenu lors de l'ajout de ce produit à votre compte Steam."),
            true,
            "claim refused",
        ),
        (
            "<div id=error_box>Une erreur, sans motif.</div>".into(),
            false,
            "none",
        ),
        (
            error("Le lien suivant ne semble pas être un URL valide."),
            false,
            "invalid address",
        ),
        (
            error("This content requires the base game."),
            true,
            "base game",
        ),
        (error("Texte jamais vu."), true, "other"),
        (
            "<h2>Merci</h2><p>Une erreur de jeu de base, écrite ailleurs.</p>".into(),
            false,
            "none",
        ),
        (
            error("Texte caché.").replace("<div", "<div style='display:none'"),
            false,
            "none",
        ),
        ("<div id=error_box></div>".into(), false, "none"),
    ]
    .into_iter()
    .enumerate()
    {
        let tab = lab
            .tab(publish(&format!("/freelicense/trial-{n}"), &body))
            .await;
        let seen = value(&tab, ANSWER_JS).await;
        assert_eq!(
            (&seen["refused"], &seen["hint"], &seen["added"]),
            (&json!(refused), &json!(hint), &json!(true)),
            "{body}"
        );
        let text = seen.to_string();
        for quoted in ["Texte", "Merci", "failure", "lien", "problème"] {
            assert!(!text.contains(quoted), "{text}");
        }
        tab.close().await;
    }
    // The product page itself is not an answer.
    let tab = lab.tab(publish("/app/9020/", &error("x"))).await;
    let js = format!("return (() => {{ {ANSWER_JS} }})() === null;");
    assert_eq!(value(&tab, &js).await, json!(true));
    tab.close().await;
    lab.done().await;
}

/// Every way an order page can end in "order button", and what the log says of each. All of them
/// return the same error.
#[tokio::test(flavor = "multi_thread")]
async fn every_order_that_never_gets_ready_is_told_apart() {
    const BUTTON: &str = "<button>Ajouter à la bibliothèque</button>";
    const LOCKED: &str = "<button disabled>Ajouter à la bibliothèque</button>";
    let free = "<p>Jeu</p><p>0,00 €</p>";
    let cases = [
        // An agreement to tick keeps the button disabled.
        (
            "agreement",
            format!("{free}<h2>Contrat de licence</h2><label><input type=checkbox> J'ai lu</label>{LOCKED}"),
            ["button disabled", "\"licence\"", "1 unticked"],
        ),
        // An agreement shown instead of the order.
        (
            "eula",
            "<div role=dialog><h2>Contrat de licence utilisateur final</h2><button disabled>Accepter</button></div>".into(),
            ["button missing", "\"accept\"", "1 dialogs"],
        ),
        (
            "age",
            "<h1>Saisissez votre date de naissance</h1><select><option>1</select><button disabled>Continuer</button>".into(),
            ["button missing", "\"age\"", "1 fields"],
        ),
        (
            "label",
            format!("{free}<button>Passer la commande</button>"),
            ["button missing", "\"order\"", "1 amounts"],
        ),
        (
            "nested",
            format!("{free}<div id=h></div><script>h.attachShadow({{mode:'open'}}).innerHTML = '{BUTTON}'</script>"),
            ["button missing", "\"add to library\"", "0 disabled"],
        ),
        (
            "twice",
            format!("{free}{BUTTON}{BUTTON}"),
            ["several buttons", "2 final buttons", " 2 buttons"],
        ),
        (
            "waiting",
            format!("{free}{LOCKED}"),
            ["button disabled", "topics []", "0 unticked"],
        ),
        (
            "word",
            format!("<p>Jeu</p><p>Gratuit</p>{BUTTON}"),
            ["amount missing", "\"free\"", "0 amounts"],
        ),
        (
            "error",
            "<p>Une erreur est survenue</p><button>Réessayer</button>".into(),
            ["button missing", "\"error\"", "\"retry\""],
        ),
        (
            "blank",
            String::new(),
            ["button missing", " 0 buttons", "0 short lines"],
        ),
        (
            "restless",
            format!("{free}{BUTTON}<div id=n></div><script>setInterval(() => n.append(document.createElement('hr'), Object.assign(document.createElement('p'), {{textContent: 'n°' + n.children.length}})), 300)</script>"),
            ["never settled", "still changing yes", "1 amounts"],
        ),
    ];
    let lab = Lab::new("stalled");
    let epic = super::epic::epic(&SITE);
    let (cases, epic, tabs) = (&cases, &epic, &lab);
    let turn = |from: usize| async move {
        for (name, body, wanted) in cases.iter().skip(from).step_by(3) {
            let page = publish(&format!("/stalled-{name}/purchase"), body);
            let page = tabs.browser.open(&SITE, &tabs.account, page, View::Hidden);
            let tab = Tab::new(page.await.unwrap(), &SITE, Duration::from_secs(3));
            let out = epic.order(&tab, &order_args("Jeu")).await;
            let what = "order button";
            assert_eq!(out, Err(StoreError::StoreChanged { what }), "{name}");
            let [told] = tab.told().try_into().expect(name);
            for part in wanted {
                assert!(told.contains(part), "{name}: {part} not in {told}");
            }
            for text in ["J'ai lu", "Jeu", "0,00", "Saisissez", "survenue"] {
                assert!(!told.contains(text), "{name}: {told}");
            }
            tab.close().await;
        }
    };
    tokio::join!(turn(0), turn(1), turn(2));
    lab.done().await;
}

/// razzia never stores a password, in a window of its own or in one shown to the user.
#[tokio::test(flavor = "multi_thread")]
async fn no_window_saves_passwords() {
    let lab = Lab::new("passwords");
    for (view, path) in [
        (View::Hidden, "/passwords-a"),
        (View::AsUser, "/passwords-b"),
    ] {
        let tab = lab.tab_in(view, publish(path, "x")).await;
        value(&tab, "return 1;").await;
        let mut windows = app().webview_windows().into_values();
        let window = windows
            .find(|w| w.url().is_ok_and(|u| u.path() == path))
            .unwrap();
        let (tx, rx) = mpsc::channel();
        window
            .with_webview(move |w| tx.send(crate::filter::saves_passwords(&w)).unwrap())
            .unwrap();
        assert_eq!(rx.recv().unwrap(), Ok(false));
        tab.close().await;
    }
    lab.done().await;
}

/// WebView2 forgets a cookie without an expiry date as soon as the last window of the profile is
/// gone, whereas a dated one survives. A login remembered by such a cookie cannot be renewed later.
#[tokio::test(flavor = "multi_thread")]
async fn a_cookie_without_a_date_dies_with_the_last_window() {
    let lab = Lab::new("undated");
    let page = publish("/undated", "x");
    let tab = lab.tab(page.clone()).await;
    let set = "document.cookie = 'undated=1; path=/; secure';
        document.cookie = 'dated=1; path=/; secure; max-age=28800'; return document.cookie;";
    let seen = value(&tab, set).await.to_string();
    assert!(
        seen.contains("undated=1") && seen.contains("; dated=1"),
        "{seen}"
    );
    // Same flush delay as after a login.
    wait(6000).await;
    tab.close().await;
    // The folder can only be renamed once the browser processes have ended.
    let (from, to) = (lab.profile(), lab.root.join("moved"));
    let mut tries = 0;
    while std::fs::rename(&from, &to).is_err() {
        tries += 1;
        assert!(tries < 120, "profile still in use");
        wait(250).await;
    }
    std::fs::rename(&to, &from).unwrap();
    let tab = lab.tab(page).await;
    assert_eq!(
        value(&tab, "return document.cookie;").await,
        json!("dated=1")
    );
    tab.close().await;
    lab.done().await;
}

/// The log is attached to public reports: a page full of personal data leaves none of it there,
/// whatever the store.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_personal_reaches_the_log() {
    const SECRETS: [&str; 9] = [
        "dupont",
        "camille",
        "203.0.113",
        "4242",
        "jeton",
        "mabanque",
        "8,99",
        "secrete",
        "paris",
    ];
    let lab = Lab::new("personal");
    let body = "<title>Camille Dupont</title><main id=dupont class=camille data-user=dupont>
        <h1>Bonjour Camille Dupont</h1><p>camille.dupont@mabanque.test</p><p>203.0.113.7</p>
        <p>Carte 4242 4242</p><p>8,99 €</p><p>erreur pour dupont à Paris</p>
        <button id=dupont title=Camille aria-label=Dupont>Continuer en tant que Camille Dupont</button>
        <button>c***@mabanque.test</button><a href='/dupont'>dupont@mabanque.test</a>
        <input value='camille' name=dupont placeholder='Paris'><input type=password value=secrete>
        <iframe width=99 height=99 src='/camille/dupont?jeton=secrete'></iframe>
        <iframe width=99 height=99 src='https://fixture.localhost/id/login/switch-account?user=camille'></iframe>
        <camille-dupont style='display:block'>12</camille-dupont></main>
        <script>document.cookie = 'jeton=secrete'; localStorage.jeton = 'secrete'</script>";
    let epic = super::epic::epic(&SITE);
    publish("/purchase", body);
    for path in ["/purchase", "/compte/camille.dupont"] {
        let page = url(publish(path, body).path());
        let page = Url::parse_with_params(page.as_str(), [("jeton", "secrete")]).unwrap();
        let page = lab.browser.open(&SITE, &lab.account, page, View::Hidden);
        let tab = Tab::new(page.await.unwrap(), &SITE, Duration::from_secs(1));
        assert!(epic.order(&tab, &order_args("Camille")).await.is_err());
        let gone = tab.read(
            "landmark",
            Value::Null,
            "return document.body.innerText;",
            |_: &u32| true,
        );
        assert!(gone.await.is_err());
        let told = tab.told();
        assert_eq!(told.len(), 2);
        for line in &told {
            let low = line.to_lowercase();
            assert!(!SECRETS.iter().any(|s| low.contains(s)), "{line}");
            assert!(
                !line.contains('@') && !line.contains('?') && !line.contains('€'),
                "{line}"
            );
            assert!(
                line.contains("3 account rows") || line.contains("2 account rows"),
                "{line}"
            );
            assert!(
                line.contains("2 iframes [\"unknown\", \"account choice\"]"),
                "{line}"
            );
        }
        let place = if path == "/purchase" {
            "page order, path /purchase,"
        } else {
            "page unknown, path other,"
        };
        assert!(told[0].contains(place), "{}", told[0]);
        tab.close().await;
    }
    // In front of the user, nothing is explained.
    let page = lab
        .browser
        .open(&SITE, &lab.account, url("/purchase"), View::Hidden);
    let tab = Tab::new(page.await.unwrap(), &SITE, Duration::from_secs(1)).quiet();
    assert!(epic.order(&tab, &order_args("Camille")).await.is_err());
    assert_eq!(tab.told(), Vec::<String>::new());
    tab.close().await;
    lab.done().await;
}

/// The account to confirm, in a frame of the order or in its place, is its own reason. Hidden, or
/// any other login frame, it changes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_to_confirm_is_not_a_changed_store() {
    use razzia_contracts::offer::ActionReason;
    let frame = |path: &str, size: u32| {
        format!("<p>Jeu</p><p>0,00 €</p><iframe width={size} height={size} src='{path}'></iframe>")
    };
    let choice = "/id/login/switch-account";
    let confirm = StoreError::Action(ActionReason::SessionExpired);
    let what = "order button";
    let changed = StoreError::StoreChanged { what };
    publish(
        choice,
        "<h1>Bon retour</h1><button>camille@exemple.test</button>",
    );
    publish("/id/login", "<h1>Connexion</h1>");
    let lab = Lab::new("choice");
    let epic = super::epic::epic(&SITE);
    for (path, body, wanted) in [
        ("/choice-a/purchase", frame(choice, 300), &confirm),
        ("/choice-b/purchase", frame(choice, 1), &changed),
        ("/choice-c/purchase", frame("/id/login", 300), &changed),
        (choice, "<h1>Bon retour</h1>".into(), &confirm),
    ] {
        let page = lab
            .browser
            .open(&SITE, &lab.account, publish(path, &body), View::Hidden);
        let tab = Tab::new(page.await.unwrap(), &SITE, Duration::from_secs(1));
        let out = epic.order(&tab, &order_args("Jeu")).await;
        assert_eq!(out.as_ref(), Err(wanted), "{path}: {:?}", tab.told());
        assert_eq!(tab.told()[0].contains("account choice"), *wanted == confirm);
        tab.close().await;
    }
    lab.done().await;
}

/// A slow page sends its order well after the acceptance: the window is still there, and closes
/// as soon as the order is over.
#[tokio::test(flavor = "multi_thread")]
async fn an_order_sent_late_still_leaves() {
    let name = "late";
    let extra = "<script>addEventListener('click', e => { if (e.target.id !== 'ok') return;
        e.stopImmediatePropagation(); localStorage.accepts = Number(localStorage.accepts ?? 0) + 1;
        document.body.textContent = '';
        setTimeout(async () => { await fetch('/sent-late'); document.body.textContent = 'Merci'; }, 12000); }, true)</script>";
    let path = Path {
        name,
        speaks: Speaks::French,
        extra,
        waiver_after: Some(500),
        freeze: 0,
        dry_run: false,
    };
    assert_eq!(walk(path).await, (CLICKED, 1, 1));
    assert_eq!(hits("/sent-late"), 1);
}

/// The page at an address of the test's own: its structure is the real one's.
fn account_page(name: &str) -> &'static epic::AccountPage {
    let path = format!("/id/login/switch-account-{name}");
    Box::leak(Box::new(epic::AccountPage {
        host: "accounts.localhost",
        path: Box::leak(path.into_boxed_str()),
    }))
}

/// Where the click leads, by default: back to the store.
fn back(name: &str) -> String {
    format!("location.href='https://fixture.localhost/back/{name}'")
}

const ID: &str = "0a1b2c3d4e5f60718293a4b5c6d7e8f9";
const DIFFERENT: &str = "<button type=button id=use-different-account onclick='location.href=`/wrong`'>Utiliser un autre compte</button>";
const MANAGE: &str = "<button type=button id=manage-accounts onclick='location.href=`/wrong`'><svg width=9 height=9></svg>Gérer les comptes</button>";

fn account_row(on_click: &str) -> String {
    format!(
        "<div role=button tabindex=0 id=account-{ID} onclick=\"{on_click}\"><svg width=20 height=20></svg><div><p>Camille</p><p>camille@exemple.test</p></div></div>"
    )
}

/// Structure observed on 2026-12-30, with an invented account. Same order, same nesting, one
/// frame out of sight, and the page fills in after loading.
fn accounts(rows: &str, others: &str) -> String {
    let page = format!(
        "<iframe width=0 height=0 style='display:none'></iframe>
         <div role=presentation><div tabindex=0 data-testid=sentinelStart></div>
         <div role=presentation tabindex=-1><div role=none><div role=main tabindex=-1 data-testid=modal-content>
         <h1>Choisissez votre compte</h1><ul>{rows}</ul>
         <div>{DIFFERENT}</div><p>Aide : <a id=need-help-link href=/wrong>nous contacter</a></p><div>{MANAGE}</div>{others}
         </div></div></div><div tabindex=0 data-testid=sentinelEnd></div></div>"
    );
    let page = serde_json::to_string(&page).unwrap();
    format!(
        "<script>setTimeout(() => document.body.insertAdjacentHTML('beforeend', {page}), 700)</script>"
    )
}

/// An Epic whose account page is known, and the address of that page.
fn with_accounts(name: &str, body: &str) -> (epic::Epic, Url) {
    let known = account_page(name);
    publish(known.path, body);
    publish(
        &format!("/back/{name}"),
        "<script>localStorage.confirmed = 1</script>",
    );
    let address = format!("https://accounts.localhost{}", known.path);
    let epic = epic::Epic {
        accounts: Some(known),
        login: Box::leak(address.clone().into_boxed_str()),
        ..super::epic::epic(&SITE)
    };
    (epic, Url::parse(&address).unwrap())
}

fn hits(path: &str) -> usize {
    HITS.lock().unwrap().iter().filter(|p| *p == path).count()
}

/// Anything not recognised exactly: no click at all.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_is_only_clicked_alone_on_the_known_page() {
    let owner = Lab::new("accounts");
    let lab = &owner;
    let row = |name: &str| account_row(&back(name));
    let one = |name: &str, from: &str, to: &str| {
        let row = row(name);
        assert!(row.contains(from), "{from}");
        accounts(&row.replacen(from, to, 1), "")
    };
    let with = |name: &str, others: &str| accounts(&row(name), others);
    let without = |name: &str, part: &str| {
        // The page is a JSON text inside its script.
        let part = serde_json::to_string(part).unwrap();
        let page = accounts(&row(name), "");
        assert!(page.contains(part.trim_matches('"')), "{part}");
        page.replacen(part.trim_matches('"'), "", 1)
    };
    let twin = |name: &str, id: &str| row(name) + &row(name).replace(ID, id);
    let cases = [
        ("one", accounts(&row("one"), ""), true),
        ("empty", accounts("", ""), false),
        (
            "two",
            accounts(&twin("two", "ffffffffffffffffffffffffffffffff"), ""),
            false,
        ),
        ("same", accounts(&row("same").repeat(2), ""), false),
        (
            "unlike",
            accounts(&(row("unlike") + "<li>autre@exemple.test</li>"), ""),
            false,
        ),
        (
            "hiding",
            with("hiding", "<p hidden>autre@exemple.test</p>"),
            false,
        ),
        ("short", one("short", ID, "0a1b2c3d"), false),
        (
            "nameless",
            one("nameless", "camille@exemple.test", "Camille"),
            false,
        ),
        ("role", one("role", "role=button", "role=link"), false),
        (
            "disabled",
            one("disabled", "role=button", "role=button aria-disabled=true"),
            false,
        ),
        (
            "nested",
            one("nested", "<p>Camille</p>", "<button>Camille</button>"),
            false,
        ),
        (
            "title",
            without("title", "<h1>Choisissez votre compte</h1>"),
            false,
        ),
        ("titles", with("titles", "<h2>Suite</h2>"), false),
        ("different", without("different", DIFFERENT), false),
        ("manage", without("manage", MANAGE), false),
        ("password", with("password", "<input type=password>"), false),
        ("field", with("field", "<input type=hidden>"), false),
        (
            "button",
            with("button", "<button>Continuer</button>"),
            false,
        ),
        (
            "frame",
            with("frame", "<iframe width=99 height=99></iframe>"),
            false,
        ),
        (
            "shadow",
            with("shadow", "<div id=h></div>")
                + "<script>setTimeout(() => h.attachShadow({mode:'open'}), 800)</script>",
            false,
        ),
        (
            "moving",
            with("moving", "")
                + "<script>setTimeout(() => document.body.insertAdjacentHTML('beforeend', '<a href=x>x</a>'), 1000)</script>",
            false,
        ),
    ];
    let cases = &cases;
    let turn = |from: usize| async move {
        for (name, body, clicked) in cases.iter().skip(from).step_by(4) {
            let (epic, page) = with_accounts(name, body);
            let tab = lab.tab(page.clone()).await;
            assert_eq!(epic.choose_account(&tab).await, Ok(*clicked), "{name}");
            assert_eq!(epic.has_chosen(), *clicked, "{name}");
            assert_eq!(
                hits(&format!("/back/{name}")),
                usize::from(*clicked),
                "{name}"
            );
            if *clicked {
                // The same page again: the only click has been used.
                tab.goto(page).await.unwrap();
                assert_eq!(epic.choose_account(&tab).await, Ok(false));
                assert_eq!(hits("/back/one"), 1);
            }
            tab.close().await;
        }
    };
    tokio::join!(turn(0), turn(1), turn(2), turn(3));
    // Without a known page, not even the right one is clicked.
    let (_, page) = with_accounts("off", &accounts(&row("off"), ""));
    let tab = lab.tab(page).await;
    let out = super::epic::epic(&SITE).choose_account(&tab).await;
    assert_eq!((out, hits("/back/off")), (Ok(false), 0));
    tab.close().await;
    owner.done().await;
}

/// What follows the click: only the store lets the check go on.
#[tokio::test(flavor = "multi_thread")]
async fn after_the_account_click_anything_but_the_store_stops() {
    use razzia_contracts::offer::ActionReason;
    let lab = Lab::new("after-account");
    publish("/id/login/password", "<input type=password>");
    let on_click = |js: &str| accounts(&account_row(js), "");
    let inside = |html: &str| on_click(&format!("document.body.innerHTML = '{html}'"));
    let code = Err(StoreError::Action(ActionReason::TwoFactor));
    for (name, body, wanted) in [
        ("to-password", inside("<input type=password>"), Ok(false)),
        (
            "to-code",
            inside("<input autocomplete=one-time-code>"),
            code,
        ),
        (
            "to-login",
            on_click("location.href='/id/login/password'"),
            Ok(false),
        ),
        ("to-nothing", on_click("void 0"), Ok(false)),
    ] {
        let (epic, page) = with_accounts(name, &body);
        let tab = lab.tab(page).await;
        assert_eq!(epic.choose_account(&tab).await, wanted, "{name}");
        assert_eq!(epic.choose_account(&tab).await, wanted, "{name}, again");
        tab.close().await;
    }
    lab.done().await;
}

fn asked_before_order(name: &'static str, until: &str, dry_run: bool) -> (Path, epic::Epic) {
    let (epic, page) = with_accounts(name, &accounts(&account_row(&back(name)), ""));
    let extra = format!("<script>if ({until}) location.replace('{page}')</script>");
    let path = Path {
        name,
        speaks: Speaks::French,
        extra: Box::leak(extra.into_boxed_str()),
        waiver_after: Some(500),
        freeze: 0,
        dry_run,
    };
    (path, epic)
}

/// The account confirmed once, the whole claim is checked again from the product page.
#[tokio::test(flavor = "multi_thread")]
async fn an_order_that_asks_for_the_account_starts_again_once() {
    use razzia_contracts::offer::ActionReason;
    let (path, epic) = asked_before_order("asked", "!localStorage.confirmed", false);
    assert_eq!(walk_as(path, epic).await, (CLICKED, 1, 1));
    assert_eq!(hits("/back/asked"), 1);
    assert_eq!(hits("/fr/p/game-asked"), 2);

    let (path, epic) = asked_before_order("asked-dry", "!localStorage.confirmed", true);
    let dry = Ok(ClaimOutcome::Stopped(Refusal::DryRun));
    assert_eq!(walk_as(path, epic).await, (dry, 0, 0));

    // Epic asks again: no second click, and the order is never reached.
    let (path, epic) = asked_before_order("asked-twice", "true", false);
    let expired = Err(StoreError::Action(ActionReason::SessionExpired));
    assert_eq!(walk_as(path, epic).await, (expired, 0, 0));
    assert_eq!(hits("/back/asked-twice"), 1);
}

/// The real login page first shows itself, then leads to the account page.
fn starting_at_login(name: &str, epic: epic::Epic) -> epic::Epic {
    let path = format!("/id/login/start-{name}");
    publish(
        &path,
        &format!(
            "<script>setTimeout(() => location.replace('{}'), 1200)</script>",
            epic.login
        ),
    );
    epic::Epic {
        login: Box::leak(format!("https://accounts.localhost{path}").into_boxed_str()),
        ..epic
    }
}

/// Store pages that are only logged in once the account was confirmed.
const REMEMBERED: &str = "<script>
        const on = !!localStorage.confirmed;
        document.write(`<egs-navigation isloggedin=${on}></egs-navigation>`);
        window.__reactRouterDataRouter = { state: { loaderData: { root: { isAuthenticated: on } } } };</script>";

/// What a check does when the store says "logged out": one hidden click, then the same session is
/// read again. Refused, it stays logged out and the engine tells the user.
#[tokio::test(flavor = "multi_thread")]
async fn a_forgotten_session_is_confirmed_then_read_again() {
    use razzia_contracts::store::SessionStatus::{Connected, Disconnected};
    publish("/fr/", REMEMBERED);
    for (name, rows, wanted) in [("renew", 1, Connected), ("renew-two", 2, Disconnected)] {
        let lab = Lab::new(name);
        std::fs::create_dir_all(lab.profile()).unwrap();
        let (epic, _) = with_accounts(name, &accounts(&account_row(&back(name)).repeat(rows), ""));
        let epic = starting_at_login(name, epic);
        let browser = std::sync::Arc::new(Webviews::new(app(), lab.root.clone()));
        let shop = Shop::new(browser, epic);
        assert_eq!(shop.session(&lab.account).await, Ok(wanted), "{name}");
        // The next reading of the same check: nothing more is clicked.
        assert_eq!(shop.session(&lab.account).await, Ok(wanted), "{name}");
        assert_eq!(hits(&format!("/back/{name}")), usize::from(rows == 1));
        lab.done().await;
    }
}

/// The end of a claim is told too, whatever the page has become.
#[tokio::test(flavor = "multi_thread")]
async fn the_page_after_the_click_is_told_without_its_text() {
    let lab = Lab::new("after-click");
    let ends = [
        (
            "/end/order",
            "<h1>Encore une étape</h1><p>Camille</p>",
            "page order",
            "security check",
        ),
        (
            "/end/choice",
            "<h1>Camille</h1>",
            "page account choice",
            "topics []",
        ),
        (
            "/end-refused",
            "<p>Erreur pour Camille</p><script>fetch('/nowhere')</script>",
            "1 refused",
            "\"error\"",
        ),
        (
            "/end-busy",
            "<p>Traitement en cours</p><i role=progressbar style='display:block;width:9px;height:9px'></i>",
            "1 busy",
            "processing",
        ),
    ];
    for (path, body, kind, topic) in ends {
        let tab = lab.tab(publish(path, body)).await;
        wait(500).await;
        tab.tell("after the click").await;
        let [told] = tab.told().try_into().unwrap();
        assert!(told.starts_with("after the click"), "{told}");
        assert!(told.contains(kind) && told.contains(topic), "{told}");
        assert!(!told.to_lowercase().contains("camille"), "{told}");
        tab.close().await;
    }
    lab.done().await;
}

/// The observation gives the structure needed to recognise the page, and nothing about its owner.
#[tokio::test(flavor = "multi_thread")]
async fn an_observation_only_gives_the_structure() {
    let lab = Lab::new("observe");
    let body = "<title>Camille</title><h1>Welcome back</h1><h2>Camille Dupont</h2>
        <ul id=account-list><li><button id=account-0123abcd class='card dupont' data-testid=user-row-camille aria-label=Camille onclick='window.clicks = 1'>
        <img alt=Camille src=x><b>Camille Dupont</b> c***@mabanque.test</button></li></ul>
        <a href='/dupont?jeton=secrete' role=camille>Autre</a><input type=email value=camille@mabanque.test name=dupont>
        <script>document.cookie = 'jeton=secrete'</script>";
    let tab = lab.tab(publish("/observe", body)).await;
    let seen = crate::observe::structure(&tab).await.unwrap();
    assert_eq!(seen["controls"][0]["id"], json!("account-x8"));
    assert_eq!(seen["controls"][0]["test"], json!("user-row-x7"));
    assert_eq!(seen["controls"][0]["classes"], json!("card-x6"));
    assert_eq!(seen["controls"][0]["parent"]["tag"], json!("li"));
    assert_eq!(seen["controls"][0]["address"], json!(true));
    assert_eq!(seen["headings"][0]["known"], json!(5));
    assert_eq!(seen["headings"][1]["known"], json!(-1));
    let printed = format!("{seen}{}", tab.describe().await).to_lowercase();
    for secret in [
        "camille", "dupont", "mabanque", "jeton", "secrete", "0123abcd", "@",
    ] {
        assert!(!printed.contains(secret), "{secret}: {printed}");
    }
    assert_eq!(value(&tab, CLICKS).await, json!(0));
    tab.close().await;
    lab.done().await;
}

#[test]
fn only_a_login_or_an_order_is_observed() {
    let epic = epic::Epic::new();
    let place = |r| epic.observed(r).map(|u| u.path().to_owned());
    assert_eq!(place(None).unwrap(), "/id/login");
    assert_eq!(place(Some("aaaa-bbbb")).unwrap(), "/purchase");
    for wrong in ["", "aaaa", "aaaa-bb/b", "aaaa-bbbb&x=1"] {
        assert!(place(Some(wrong)).is_err(), "{wrong}");
    }
}

/// "Clicked" alone does not say whether the store went to the end.
#[tokio::test(flavor = "multi_thread")]
async fn a_click_says_whether_its_end_was_seen() {
    use crate::tab::End;
    let lab = Lab::new("ends");
    let click = "document.body.click(); return true;";
    for (end, wanted) in [
        (None, ", end not seen"),
        (Some(End::Message), ", end seen: message"),
        (Some(End::Store), ", end seen: back to the store"),
    ] {
        let tab = lab.tab(publish("/ends", "x")).await;
        assert_eq!(tab.end(), "");
        let permit = FinalClickPermit::after_commit();
        tab.final_click(Value::Null, click, permit).await.unwrap();
        if let Some(end) = end {
            tab.set_end(end);
        }
        assert_eq!(tab.end(), wanted);
        tab.close().await;
    }
    lab.done().await;
}
