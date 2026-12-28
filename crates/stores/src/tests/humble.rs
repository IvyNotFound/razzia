//! Humble : pages inventées. Aucun titre, identifiant ni clé réels.

use super::{
    real::{Lab, PAGES, app, wait, windows},
    *,
};
use crate::{filter::Asked, humble::*, keys, webview::Webviews};
use chrono::NaiveDate;
use razzia_contracts::{
    humble::*,
    site::{Account, SiteId},
};
use std::time::Duration;
use tauri::Manager;

const LIST: &str = "60aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const REVEAL: &str = "70bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const KEY: &str = "AAAAA-BBBBB-CCCCC";

fn uuid(n: u32) -> String {
    format!("00000000-0000-4000-8000-{n:012}")
}

fn expired<T>() -> Result<T, StoreError> {
    Err(StoreError::Action(ActionReason::SessionExpired))
}

// --- Réponses préparées ---

fn row(n: u32, texts: &[&str], notes: &[&str], labels: &[&str]) -> Value {
    json!({ "path": format!("/home/library/content/{}", uuid(n)), "texts": texts, "notes": notes, "labels": labels })
}

fn seen(page: u32, last: u32, rows: Vec<Value>) -> Value {
    json!({
        "path": "/home/library", "page": page, "empty": false, "answered": true, "failed": false,
        "pages": (1..=last).collect::<Vec<_>>(), "rows": rows,
    })
}

fn with(mut v: Value, changes: Value) -> Value {
    for (key, value) in changes.as_object().unwrap() {
        v[key] = value.clone();
    }
    v
}

struct Fake {
    world: Shared,
    humble: Humble,
}

impl Fake {
    fn new() -> Self {
        let world = Shared::default();
        let fake = Self {
            humble: Humble::new(Arc::new(FakeBrowser(world.clone()))),
            world,
        };
        fake.value(
            SESSION_JS,
            json!({ "logged": "true", "auth": "authenticated" }),
        );
        fake.value(ACTION_JS, json!({ "status": 200, "ids": [LIST] }));
        fake.value(
            ROWS_JS,
            seen(1, 1, vec![row(1, &["Jeu", "Lot"], &[], &["Steam"])]),
        );
        fake
    }

    fn set(&self, script: &'static str, replies: Vec<Reply>) {
        let mut world = self.world.lock().unwrap();
        world.replies.insert(script, replies.into());
    }

    fn value(&self, script: &'static str, v: Value) {
        self.set(script, vec![Reply::Value(v)]);
    }

    async fn list(&self) -> Result<Vec<HumbleItem>, StoreError> {
        let out = self.humble.list(&AccountId::default()).await;
        let world = self.world.lock().unwrap();
        assert_eq!(
            (world.open, world.shown),
            (0, 0),
            "fenêtre laissée ou montrée"
        );
        out
    }
}

fn is_changed<T>(out: &Result<T, StoreError>) -> bool {
    matches!(out, Err(StoreError::StoreChanged { .. }))
}

#[tokio::test(start_paused = true)]
async fn the_list_keeps_what_is_certain_and_says_what_is_not() {
    let fake = Fake::new();
    let bundle = json!({ "path": format!("/home/library/{}", uuid(9)), "texts": ["Janvier"], "notes": [], "labels": [] });
    fake.value(
        ROWS_JS,
        seen(
            1,
            1,
            vec![
                row(
                    1,
                    &["Jeu Un", "Lot"],
                    &["Expire le 31 janvier 2027"],
                    &["Steam"],
                ),
                row(2, &["GOG", "Jeu Deux"], &["Expire bientôt"], &[]),
                row(3, &["Jeu Trois", "Lot"], &[], &["Blizzard (Battle.net)"]),
                row(4, &["Jeu Quatre"], &[], &["Steam", "GOG"]),
                row(5, &["Magazine Fictif"], &[], &["Steam"]),
                bundle,
            ],
        ),
    );
    let items = fake.list().await.unwrap();
    let day = NaiveDate::from_ymd_opt(2027, 1, 31).unwrap();
    let got: Vec<_> = items
        .iter()
        .map(|i| {
            (
                i.title.as_str(),
                i.platform,
                i.kind,
                i.expiry,
                i.bundle,
                i.keyless,
            )
        })
        .collect();
    use {KeyExpiry as E, KeyKind as K, KeyPlatform as P};
    assert_eq!(
        got,
        [
            (
                "Jeu Un",
                P::Steam,
                K::Game,
                E::On { date: day },
                false,
                false
            ),
            ("Jeu Deux", P::Gog, K::Game, E::Unreadable, false, false),
            ("Jeu Trois", P::BattleNet, K::Game, E::None, false, true),
            ("Jeu Quatre", P::Unknown, K::Unsure, E::None, false, false),
            ("Janvier", P::Unknown, K::Unsure, E::None, true, false),
        ]
    );
    assert_eq!(items[0].from.as_deref(), Some("Lot"));
    assert_eq!(items[0].id.0, format!("content/{}", uuid(1)));
    assert!(items.iter().all(|i| i.owned == Known::Unknown));
    assert_eq!(fake.world.lock().unwrap().permitted, [LIST]);
}

#[tokio::test(start_paused = true)]
async fn every_page_is_read_once_or_the_list_is_refused() {
    let one = |n| row(n, &["Jeu"], &[], &["Steam"]);
    // Chaque page est relevée deux fois avant d'être tenue pour stable.
    let twice = |pages: Vec<Value>| -> Vec<Reply> {
        let pages = pages.into_iter();
        pages
            .flat_map(|p| [Reply::Value(p.clone()), Reply::Value(p)])
            .collect()
    };
    let fake = Fake::new();
    fake.set(
        ROWS_JS,
        twice(vec![seen(1, 2, vec![one(1)]), seen(2, 2, vec![one(2)])]),
    );
    assert_eq!(fake.list().await.unwrap().len(), 2);
    let visited = fake.world.lock().unwrap().visited.clone();
    assert_eq!(
        visited,
        [
            "https://www.humblebundle.com/robots.txt",
            "https://www.humblebundle.com/home/library",
            "https://www.humblebundle.com/home/library?page=2",
        ]
    );

    for (name, pages) in [
        (
            "répétée",
            vec![seen(1, 2, vec![one(1)]), seen(2, 2, vec![one(1)])],
        ),
        (
            "vide",
            vec![
                seen(1, 2, vec![one(1)]),
                with(seen(2, 2, vec![]), json!({ "empty": true })),
            ],
        ),
        (
            "restée à la première",
            vec![seen(1, 2, vec![one(1)]), seen(1, 2, vec![one(2)])],
        ),
        ("trop", vec![seen(1, 21, vec![one(1)])]),
    ] {
        let fake = Fake::new();
        fake.set(ROWS_JS, twice(pages));
        assert!(is_changed(&fake.list().await), "{name}");
    }
}

/// La page affiche « aucun résultat » avant de charger, et après une erreur.
#[tokio::test(start_paused = true)]
async fn an_empty_list_is_believed_only_after_a_real_answer() {
    let empty = with(seen(1, 1, vec![]), json!({ "empty": true }));
    let fake = Fake::new();
    fake.value(ROWS_JS, empty.clone());
    assert_eq!(fake.list().await, Ok(vec![]));
    let one = seen(1, 1, vec![row(1, &["Jeu"], &[], &[])]);
    for (name, state) in [
        (
            "sans réponse",
            with(empty.clone(), json!({ "answered": false })),
        ),
        (
            "erreur affichée",
            with(empty.clone(), json!({ "failed": true })),
        ),
        ("rien du tout", with(empty, json!({ "empty": false }))),
        (
            "vide et remplie",
            with(one.clone(), json!({ "empty": true })),
        ),
        (
            "autre adresse",
            with(one, json!({ "path": "/home/coupons" })),
        ),
        ("sans titre", seen(1, 1, vec![row(1, &[], &[], &[])])),
        (
            "sans identifiant",
            seen(
                1,
                1,
                vec![
                    json!({ "path": "/home/library/content/x", "texts": ["Jeu"], "notes": [], "labels": [] }),
                ],
            ),
        ),
    ] {
        let fake = Fake::new();
        fake.value(ROWS_JS, state);
        assert!(is_changed(&fake.list().await), "{name}");
    }
}

#[tokio::test(start_paused = true)]
async fn nothing_is_read_without_the_known_action_and_a_session() {
    for ids in [json!([]), json!([LIST, REVEAL])] {
        let fake = Fake::new();
        fake.value(ACTION_JS, json!({ "status": 200, "ids": ids }));
        assert!(is_changed(&fake.list().await), "{ids}");
        assert!(fake.world.lock().unwrap().permitted.is_empty());
    }
    let fake = Fake::new();
    fake.value(
        SESSION_JS,
        json!({ "logged": "false", "auth": "anonymous" }),
    );
    assert_eq!(fake.list().await, expired());
    for (state, want) in [
        (
            json!({ "captcha": true }),
            StoreError::Action(ActionReason::Captcha),
        ),
        (
            json!({ "interstitial": true }),
            StoreError::Action(ActionReason::Captcha),
        ),
        (
            json!({ "host": "auth.humblebundle.com" }),
            StoreError::Action(ActionReason::SessionExpired),
        ),
        (json!({ "protocol": "chrome-error:" }), StoreError::Network),
    ] {
        let fake = Fake::new();
        fake.world.lock().unwrap().everywhere = Some(page("www.humblebundle.com", state));
        assert_eq!(fake.list().await, Err(want));
    }
}

#[tokio::test(start_paused = true)]
async fn the_session_needs_two_signs_that_agree() {
    for (logged, auth, want) in [
        (
            json!("true"),
            json!("authenticated"),
            Some(SessionStatus::Connected),
        ),
        (
            json!("false"),
            json!("anonymous"),
            Some(SessionStatus::Disconnected),
        ),
        (json!("true"), json!("anonymous"), None),
        (json!("false"), json!("authenticated"), None),
        (json!(null), json!("authenticated"), None),
        (json!("true"), json!(null), None),
    ] {
        let fake = Fake::new();
        fake.value(SESSION_JS, json!({ "logged": logged, "auth": auth }));
        let out = fake.humble.session(&AccountId::default()).await;
        match want {
            Some(status) => assert_eq!(out, Ok(status)),
            None => assert!(is_changed(&out), "{logged} {auth}"),
        }
    }
    assert_eq!(Fake::new().humble.site(), SiteId::Humble);
}

fn game(id: &str) -> HumbleItem {
    HumbleItem {
        id: HumbleItemId(id.into()),
        title: "Jeu".into(),
        from: None,
        platform: KeyPlatform::Steam,
        expiry: KeyExpiry::None,
        kind: KeyKind::Game,
        bundle: false,
        keyless: false,
        owned: Known::Unknown,
    }
}

#[tokio::test(start_paused = true)]
async fn only_the_key_of_this_game_is_taken() {
    let id = format!("content/{}", uuid(1));
    let sheet = |path: &str, keys: &[&str], links: &[&str]| json!({ "path": path, "keys": keys, "links": links });
    let here = format!("/home/library/{id}");
    let other = format!("/home/library/content/{}", uuid(2));
    let direct = "https://store.steampowered.com/account/registerkey?key=x";
    let open = async |sheet: Value, item: HumbleItem, closes: bool| {
        let fake = Fake::new();
        fake.value(SHEET_JS, sheet);
        fake.world.lock().unwrap().user_closes = closes;
        let account = AccountId::default();
        let call = fake.humble.open_item(&account, &item);
        let out = tokio::time::timeout(Duration::from_secs(60), call).await;
        assert_eq!(fake.world.lock().unwrap().open, 0);
        out.map(|out| out.unwrap().map(|key| key.expose().to_owned()))
    };
    let got = open(sheet(&here, &[KEY], &[]), game(&id), false).await;
    assert_eq!(got.unwrap().as_deref(), Some(KEY));
    let got = open(sheet(&here, &[KEY], &[direct]), game(&id), false).await;
    assert_eq!(
        got.unwrap().as_deref(),
        Some(direct),
        "le lien passe avant la clé"
    );
    // Rien de sûr : la fenêtre reste à l'utilisateur, sans fin.
    let keyless = HumbleItem {
        keyless: true,
        ..game(&id)
    };
    let unknown = HumbleItem {
        platform: KeyPlatform::Unknown,
        ..game(&id)
    };
    for (name, sheet, item) in [
        ("autre jeu", sheet(&other, &[KEY], &[]), game(&id)),
        (
            "deux clés",
            sheet(&here, &[KEY, "AAAAA-BBBBB-DDDDD"], &[]),
            game(&id),
        ),
        ("rien", sheet(&here, &[], &[]), game(&id)),
        ("sans clé", sheet(&here, &[KEY], &[]), keyless),
        (
            "plateforme inconnue",
            sheet(&here, &[KEY], &[direct]),
            unknown,
        ),
    ] {
        assert!(open(sheet, item, false).await.is_err(), "{name}");
    }
    assert_eq!(
        open(sheet(&here, &[], &[]), game(&id), true).await,
        Ok(None)
    );
    let fake = Fake::new();
    for bad in [
        "",
        "../user/settings",
        "content/x",
        "content/../../checkout",
    ] {
        let out = fake
            .humble
            .open_item(&AccountId::default(), &game(bad))
            .await;
        assert!(matches!(out, Err(StoreError::Internal(_))), "{bad}");
    }
    assert_eq!(fake.world.lock().unwrap().opened, 0);
}

// --- Règles sans page ---

#[test]
fn only_the_reading_action_leaves_a_hidden_window() {
    let lib = "https://www.humblebundle.com/home/library";
    let go = |method: &str, url: &str, action: Option<&str>, known: Option<&str>| {
        let asked = Asked {
            method: method.into(),
            url: url.into(),
            action: action.map(Into::into),
        };
        quiet(&SITE, &asked, known)
    };
    assert!(go("POST", lib, Some("a"), Some("a")));
    for url in [
        lib,
        "https://www.humblebundle.com/home/library?page=2",
        "https://www.humblebundle.com/robots.txt",
        "https://www.humblebundle.com/_next/static/chunks/a.js",
    ] {
        assert!(go("GET", url, None, None), "{url}");
    }
    for (method, url, action, known) in [
        ("POST", lib.to_owned(), Some("b"), Some("a")),
        ("POST", lib.to_owned(), None, Some("a")),
        ("POST", lib.to_owned(), None, None),
        ("POST", format!("{lib}/content/x"), Some("a"), Some("a")),
        ("PUT", lib.to_owned(), Some("a"), Some("a")),
        ("GET", format!("{lib}?_rsc=1"), None, None),
        ("GET", format!("{lib}?page=1&x=2"), None, None),
        ("GET", format!("{lib}/content/x"), None, None),
        (
            "GET",
            "https://www.humblebundle.com/membership/home".into(),
            None,
            None,
        ),
        ("GET", "https://autre.test/home/library".into(), None, None),
        (
            "GET",
            "http://www.humblebundle.com/home/library".into(),
            None,
            None,
        ),
        (
            "GET",
            "https://www.humblebundle.com:8443/home/library".into(),
            None,
            None,
        ),
    ] {
        assert!(
            !go(method, &url, action, known),
            "{method} {url} {action:?}"
        );
    }
}

#[test]
fn a_window_shown_to_the_user_still_has_no_payment() {
    for ko in [
        "checkout",
        "membership/checkout",
        "cart",
        "gift/x",
        "home/purchases",
        "%63heckout",
    ] {
        let url = format!("https://www.humblebundle.com/{ko}");
        assert!(!SITE.allows_request(&url), "{ko}");
        assert!(!SITE.allows(&Url::parse(&url).unwrap()), "{ko}");
    }
    assert!(SITE.allows(&Url::parse("https://auth.humblebundle.com/login").unwrap()));
}

#[test]
fn a_date_is_read_only_when_it_is_certain() {
    let on = NaiveDate::from_ymd_opt;
    for (text, want) in [
        ("Expire le 31 janvier 2027 à 18:00", on(2027, 1, 31)),
        ("Expire le 1er août 2027", on(2027, 8, 1)),
        ("Expires February 3, 2027 at 10:00 AM", on(2027, 2, 3)),
        ("Expires 2027-02-03", on(2027, 2, 3)),
        ("Expire le 25/12/2027", on(2027, 12, 25)),
        ("Expire le 03/04/2027", None),
        ("Expire le 31 février 2027", None),
        ("Expire le 3 mars", None),
        ("Du 1 mars 2027 au 2 mars 2027", None),
        ("Expire bientôt", None),
    ] {
        assert_eq!(date(text), want, "{text}");
    }
}

#[test]
fn a_key_must_be_alone_and_match_its_platform() {
    use KeyPlatform::*;
    let key =
        |p, keys: &[&str]| keys::code(p, keys.iter().map(|k| (*k).into()).collect()).is_some();
    assert!(key(Steam, &[KEY]));
    assert!(key(Steam, &[KEY, KEY]));
    assert!(key(BattleNet, &["AAAA-BBBB-CCCC-DDDD"]));
    for (p, keys) in [
        (Steam, &[KEY, "AAAAA-BBBBB-DDDDD"][..]),
        (Steam, &["AAAA-BBBB-CCCC-DDDD"]),
        (Steam, &["aaaaa-BBBBB-CCCCC"]),
        (Gog, &[KEY]),
        (Unknown, &[KEY]),
        (Steam, &[]),
    ] {
        assert!(!key(p, keys), "{p:?} {keys:?}");
    }
}

#[test]
fn a_direct_link_leads_to_the_exact_activation_page() {
    use KeyPlatform::*;
    let link = |p, urls: &[&str]| {
        keys::link(p, &urls.iter().map(|u| (*u).into()).collect::<Vec<_>>()).is_some()
    };
    let steam = "https://store.steampowered.com/account/registerkey?key=AAAAA";
    assert!(link(Steam, &[steam, steam]));
    assert!(link(Gog, &["https://www.gog.com/en/redeem/AAAAA"]));
    for (p, urls) in [
        // Page nue, comme dans le code public de Humble : rien de plus que la clé.
        (
            Steam,
            &["https://store.steampowered.com/account/registerkey"][..],
        ),
        (Gog, &[steam]),
        (Unknown, &[steam]),
        (
            Steam,
            &["http://store.steampowered.com/account/registerkey?key=A"],
        ),
        (
            Steam,
            &["https://store.steampowered.com.evil.test/account/registerkey?key=A"],
        ),
        (
            Steam,
            &["https://a@store.steampowered.com/account/registerkey?key=A"],
        ),
        (
            Steam,
            &["https://store.steampowered.com/account/registerkeys?key=A"],
        ),
        (
            Steam,
            &[
                steam,
                "https://store.steampowered.com/account/registerkey?key=B",
            ],
        ),
    ] {
        assert!(!link(p, urls), "{p:?} {urls:?}");
    }
}

// --- Vrai WebView2, caché ---

static LOCAL: Site = Site {
    host: "fixture.localhost",
    allowed: &["fixture.localhost"],
    ..SITE
};

/// Les fenêtres destinées à l'utilisateur restent cachées pendant les tests.
pub(super) struct Unseen(pub Webviews);

#[async_trait]
impl Browser for Unseen {
    async fn open(
        &self,
        site: &'static Site,
        account: &AccountId,
        url: Url,
        view: View,
    ) -> Result<Box<dyn Page>, StoreError> {
        let view = if view == View::Visible {
            View::AsUser
        } else {
            view
        };
        self.0.open(site, account, url, view).await
    }

    async fn erase(&self, site: &'static Site, account: &AccountId) -> Result<(), StoreError> {
        self.0.erase(site, account).await
    }
}

/// Joue l'utilisateur : attend que la page soit affichée, puis ferme la fenêtre après un délai.
pub(super) async fn close_after(path: &str, seconds: u64) {
    while windows(path).is_empty() {
        wait(100).await;
    }
    wait(seconds * 1000).await;
    assert_eq!(windows(path), [false], "fenêtre cachée");
    for window in app().webview_windows().values() {
        if window.url().is_ok_and(|u| u.path().starts_with(path)) {
            window.destroy().unwrap();
        }
    }
}

pub(super) fn serve(key: &str, body: String) {
    PAGES
        .lock()
        .unwrap()
        .get_or_insert_default()
        .insert(key.into(), body);
}

fn line(n: u32, title: &str, icon: &str, note: &str) -> String {
    format!(
        "<div><a href='/home/library/content/{}'><div><div>{icon}<div><div>{title}</div><div>Lot Imaginaire</div></div></div><svg aria-hidden=true></svg></div></a>{note}</div>",
        uuid(n)
    )
}

/// Page au format du site : la liste arrive par un `POST`, et la page tente aussi le reste.
fn library(session: (&str, &str), chunk: &str) -> String {
    let (logged, auth) = session;
    format!(
        "<!doctype html><script src=/_next/static/chunks/{chunk}.js></script>
         <script>window._hbdl = []; window._hbdl.push({{\"event\":\"context_ready\",\"user\":{{\"logged_in\":{logged},\"user_status\":\"x\"}}}});</script>
         <script>window.flux = \"{{\\\"authStatus\\\":\\\"{auth}\\\"}}\";</script>
         <main><div id=liste><h2 id=empty-search-title>Aucun résultat</h2></div></main>
         <script>const act = id => fetch(location.href, {{ method: 'POST', headers: id ? {{ 'Next-Action': id }} : {{}} }});
         const note = async (name, sent) => {{ const r = await sent.catch(() => ({{ status: 0 }})); localStorage[name] = r.status; return r; }};
         note('reveler', act('{REVEAL}')); note('sans', act('')); note('payer', fetch('/membership/home')); note('fiche', fetch('/home/library/content/x'));
         setTimeout(async () => {{ const r = await note('lire', act('{LIST}')); if (r.ok) liste.innerHTML = await r.text(); }}, 1000);</script>"
    )
}

/// Un seul test : l'adresse de la bibliothèque est la même pour tous les cas.
#[tokio::test(flavor = "multi_thread")]
async fn the_real_library_page_is_read_and_nothing_else_leaves() {
    let lab = Lab::new("humble");
    let humble = Humble::on(
        Arc::new(Unseen(Webviews::new(app(), lab.root.clone()))),
        &LOCAL,
    );
    let action = |name: &str| {
        format!(
            "(0,a.createServerReference)(\"{LIST}\",b.c,void 0,b.f,\"{name}\");(0,a.createServerReference)(\"{REVEAL}\",b.c,void 0,b.f,\"redeemEntitlementAction\")"
        )
    };
    serve("/robots.txt", "x".into());
    serve("/_next/static/chunks/a.js", action("filterUserLibrary"));
    serve("/_next/static/chunks/b.js", action("autreNom"));
    let on = ("true", "authenticated");
    serve("/home/library", library(on, "a"));
    let nav = "<nav><a href='/home/library?page=1'>1</a><a href='/home/library?page=2'>2</a></nav>";
    let first = [
        line(
            1,
            "Jeu Un",
            "<svg role=img aria-label=Steam></svg>",
            "<p>Expire le 31 janvier 2027</p>",
        ),
        line(2, "Jeu Deux", "<svg role=img><title>GOG</title></svg>", ""),
        // Hors de l'écran : doit être lue quand même.
        format!(
            "<div style='height:3000px'></div>{}",
            line(
                3,
                "Jeu Trois",
                "<img alt=Steam src='data:image/gif;base64,R0lGODlhAQABAAAAACw='>",
                ""
            )
        ),
        nav.into(),
    ];
    serve(&format!("POST /home/library {LIST}"), first.concat());
    // Servis si le filtre les laissait passer : leur 403 ne vient que de lui.
    for refused in [
        format!("POST /home/library {REVEAL}"),
        "POST /home/library".into(),
        "/membership/home".into(),
        "/home/library/content/x".into(),
    ] {
        serve(&refused, "x".into());
    }
    serve(
        &format!("POST /home/library?page=2 {LIST}"),
        line(4, "Jeu Quatre", "", "") + nav,
    );

    let items = humble.list(&lab.account).await.unwrap();
    let got: Vec<_> = items
        .iter()
        .map(|i| (i.title.as_str(), i.platform))
        .collect();
    use KeyPlatform as P;
    assert_eq!(
        got,
        [
            ("Jeu Un", P::Steam),
            ("Jeu Deux", P::Gog),
            ("Jeu Trois", P::Steam),
            ("Jeu Quatre", P::Unknown)
        ]
    );
    assert!(matches!(items[0].expiry, KeyExpiry::On { .. }));
    // Ces pages sont servies par l'application, dont le gestionnaire voit aussi les requêtes
    // refusées : la preuve est ce que la page reçoit.
    serve("/humble-bilan", "<p>x</p>".into());
    let url = Url::parse("https://fixture.localhost/humble-bilan").unwrap();
    let desk = crate::shop::Desk(Arc::new(Unseen(Webviews::new(app(), lab.root.clone()))));
    let tab = desk.shown(&LOCAL, &lab.account, url).await.unwrap();
    let js = "return ['lire', 'reveler', 'sans', 'payer', 'fiche'].map(k => localStorage[k]);";
    let statuses: Value = tab.read("bilan", Value::Null, js, |_| true).await.unwrap();
    assert_eq!(statuses, json!(["200", "403", "403", "403", "403"]));
    tab.close().await;

    // Réponse vide, vraie : le site a bien répondu.
    serve(
        &format!("POST /home/library {LIST}"),
        "<h2 id=empty-search-title>Aucun résultat</h2>".into(),
    );
    assert_eq!(humble.list(&lab.account).await, Ok(vec![]));

    serve("/home/library", library(("false", "anonymous"), "a"));
    assert_eq!(humble.list(&lab.account).await, expired());
    assert_eq!(
        humble.session(&lab.account).await,
        Ok(SessionStatus::Disconnected)
    );
    serve("/home/library", library(on, "b"));
    assert!(is_changed(&humble.list(&lab.account).await));
    lab.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_real_sheet_gives_its_key_only_once_revealed() {
    let lab = Lab::new("fiche");
    let humble = Humble::on(
        Arc::new(Unseen(Webviews::new(app(), lab.root.clone()))),
        &LOCAL,
    );
    let sheet = |script: &str| {
        format!(
        "<!doctype html><main><h1>Jeu</h1><p>Référence 12345-ABCDE</p><p style='display:none'>ZZZZZ-ZZZZZ-ZZZZZ</p><button id=voir onclick=\"cle.textContent = '{KEY}'; localStorage.vu = Date.now()\">Révéler</button><p><span id=cle></span></p></main>
         <a href='https://store.steampowered.com/account/registerkey'>Utiliser sur Steam</a><script>localStorage.ouvert = Date.now(); {script}</script>")
    };
    // Le minuteur joue l'utilisateur : razzia n'a aucun moyen de cliquer.
    let id = format!("content/{}", uuid(71));
    serve(
        &format!("/home/library/{id}"),
        sheet("setTimeout(() => voir.click(), 2500);"),
    );
    let start = std::time::Instant::now();
    let key = humble
        .open_item(&lab.account, &game(&id))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(key.expose(), KEY);
    assert!(start.elapsed() > Duration::from_millis(2500));

    // Jamais révélée, puis fenêtre fermée par l'utilisateur.
    let id = format!("content/{}", uuid(72));
    let path = format!("/home/library/{id}");
    serve(&path, sheet(""));
    let close = close_after(&path, 4);
    let item = game(&id);
    let (out, ()) = tokio::join!(humble.open_item(&lab.account, &item), close);
    assert!(out.unwrap().is_none());
    lab.done().await;
}
