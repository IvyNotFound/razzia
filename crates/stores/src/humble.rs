//! Humble Bundle : liste des clés du compte, puis fiche d'un jeu.
//!
//! La liste est remplie par une requête `POST` de la page. Révéler et payer sont des `POST` vers la
//! même adresse : seul un en-tête les distingue. En arrière-plan, la seule action permise est celle
//! que le code public du site nomme `filterUserLibrary`. L'utilisateur révèle lui-même.

use crate::{
    filter::Asked,
    keys,
    shop::{Desk, Session, require_session},
    tab::{Browser, Site, Tab, check_status},
};
use async_trait::async_trait;
use chrono::NaiveDate;
use razzia_contracts::{
    humble::*,
    offer::AccountId,
    site::{Account, SiteId},
    store::{SessionStatus, StoreError},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashSet},
    sync::Arc,
    time::Duration,
};
use tokio::time::sleep;
use url::Url;

pub(crate) static SITE: Site = Site {
    id: SiteId::Humble,
    name: "Humble Bundle",
    host: "www.humblebundle.com",
    allowed: &["humblebundle.com", "accounts.google.com"],
    blocked: &[
        "checkout",
        "cart",
        "payment",
        "payments",
        "billing",
        "membership",
        "subscription",
        "gift",
        "purchases",
    ],
    background: Some(quiet),
    exception: None,
};

const LOGIN: &str = "https://auth.humblebundle.com/self-service/login/browser?return_to=https%3A%2F%2Fwww.humblebundle.com%2Fhome%2Flibrary";
const LIBRARY: &str = "/home/library";
/// Fichier de texte du site : rien n'y tourne pendant qu'on cherche l'action de lecture.
const STILL: &str = "/robots.txt";
const MAX_PAGES: u32 = 20;
const BETWEEN_PAGES: Duration = Duration::from_secs(2);
const LOOK: Duration = Duration::from_millis(500);

/// Règle d'une fenêtre cachée : la bibliothèque, les fichiers du site, et l'action de lecture.
pub(crate) fn quiet(site: &Site, asked: &Asked, action: Option<&str>) -> bool {
    let Ok(url) = Url::parse(&asked.url) else {
        return false;
    };
    let own = url.scheme() == "https" && url.host_str() == Some(site.host) && url.port().is_none();
    let (path, query) = (url.path(), url.query().unwrap_or_default());
    let page = |query: &str| {
        let number = query.strip_prefix("page=");
        number.is_some_and(|n| n.parse::<u32>().is_ok())
    };
    let library = path == LIBRARY && (query.is_empty() || page(query));
    match asked.method.as_str() {
        "GET" => own && (library || path == STILL || path.starts_with("/_next/static/")),
        "POST" => own && library && action.is_some() && asked.action.as_deref() == action,
        _ => false,
    }
}

/// Deux indices indépendants, publiés dans la page : s'ils se contredisent, rien n'est conclu.
pub(crate) const SESSION_JS: &str = r#"
const all = [...document.scripts].map(s => s.textContent);
const find = re => all.map(s => re.exec(s)?.[1]).find(Boolean) ?? null;
return {
    logged: find(/"event":"context_ready","user":\{"logged_in":(true|false)/),
    auth: find(/\\?"authStatus\\?":\\?"(\w{1,20})\\?"/),
};"#;

/// Identifiant de l'action de lecture dans le code public. Il change à chaque version du site.
pub(crate) const ACTION_JS: &str = r#"
const load = async url => { try { return await fetch(url); } catch { throw 'network'; } };
const page = await load(ARGS.library), ids = new Set();
const html = page.ok ? await page.text() : '';
for (const src of new Set(html.match(/\/_next\/static\/chunks\/[\w.~-]+\.js/g) ?? [])) {
    const code = await (await load(src)).text();
    for (const [, id, name] of code.matchAll(/createServerReference\)\("([0-9a-f]{40,64})",[^)]{0,200}"([A-Za-z]+)"\)/g))
        if (name === ARGS.name) ids.add(id);
}
return { status: page.status, ids: [...ids] };"#;

pub(crate) const ROWS_JS: &str = include_str!("humble/cartes.js");
pub(crate) const SHEET_JS: &str = include_str!("humble/fiche.js");

#[derive(Deserialize)]
struct Signs {
    logged: Option<String>,
    auth: Option<String>,
}

impl Signs {
    fn status(&self) -> Option<SessionStatus> {
        match (self.logged.as_deref()?, self.auth.as_deref()?) {
            ("true", "authenticated") => Some(SessionStatus::Connected),
            ("false", "anonymous") => Some(SessionStatus::Disconnected),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
struct Actions {
    status: u16,
    ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Seen {
    path: String,
    page: u32,
    empty: bool,
    answered: bool,
    failed: bool,
    pages: Vec<u32>,
    rows: Vec<Row>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Row {
    path: String,
    texts: Vec<String>,
    notes: Vec<String>,
    labels: Vec<String>,
}

#[derive(Deserialize)]
struct Sheet {
    path: String,
    keys: Vec<String>,
    links: Vec<String>,
}

impl Seen {
    /// La page demandée a fini de se remplir. Vide : seulement si le site a bien répondu.
    fn ready(&self, number: u32) -> bool {
        let filled = match (self.rows.is_empty(), self.empty) {
            (false, empty) => !empty,
            (true, empty) => empty && self.answered,
        };
        self.path == LIBRARY && self.page == number && filled && !self.failed
    }
}

fn changed<T>(what: &'static str) -> Result<T, StoreError> {
    Err(StoreError::StoreChanged { what })
}

const MONTHS: [[&str; 4]; 12] = [
    ["janvier", "january", "janv", "jan"],
    ["février", "february", "févr", "feb"],
    ["mars", "march", "mars", "mar"],
    ["avril", "april", "avr", "apr"],
    ["mai", "may", "mai", "may"],
    ["juin", "june", "juin", "jun"],
    ["juillet", "july", "juil", "jul"],
    ["août", "august", "août", "aug"],
    ["septembre", "september", "sept", "sep"],
    ["octobre", "october", "oct", "oct"],
    ["novembre", "november", "nov", "nov"],
    ["décembre", "december", "déc", "dec"],
];

/// L'unique date d'une phrase, en français ou en anglais. Au moindre doute, `None`.
pub(crate) fn date(text: &str) -> Option<NaiveDate> {
    let words: Vec<String> = text
        .to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '/'))
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect();
    let day = |w: &str| w.strip_suffix("er").unwrap_or(w).parse::<u32>().ok();
    let year = |w: &str| w.parse::<i32>().ok().filter(|_| w.len() == 4);
    let mut found = BTreeSet::new();
    for (i, w) in words.iter().enumerate() {
        if let Some(month) = MONTHS.iter().position(|m| m.contains(&w.as_str())) {
            let near = |at: Option<usize>| at.and_then(|at| words.get(at)).map(String::as_str);
            let (before, after, last) =
                (near(i.checked_sub(1)), near(Some(i + 1)), near(Some(i + 2)));
            // « 31 janvier 2027 », sinon « January 31, 2027 ».
            let (d, y) = match (before.and_then(day), after.and_then(year)) {
                (Some(d), Some(y)) => (d, y),
                _ => (after.and_then(day)?, last.and_then(year)?),
            };
            found.insert(NaiveDate::from_ymd_opt(y, month as u32 + 1, d)?);
        } else if let Ok(iso) = NaiveDate::parse_from_str(w, "%Y-%m-%d") {
            found.insert(iso);
        } else if w.contains('/') {
            // 03/04/2027 : jour et mois ne se distinguent pas.
            let parts: Vec<&str> = w.split('/').collect();
            let [a, b, y] = parts.as_slice() else {
                return None;
            };
            let (a, b, y) = (day(a)?, day(b)?, year(y)?);
            let (d, m) = if a > 12 || a == b {
                (a, b)
            } else if b > 12 {
                (b, a)
            } else {
                return None;
            };
            found.insert(NaiveDate::from_ymd_opt(y, m, d)?);
        }
    }
    if found.len() == 1 {
        found.pop_first()
    } else {
        None
    }
}

fn expiry(notes: &[&str]) -> KeyExpiry {
    let warned: Vec<&&str> = notes
        .iter()
        .filter(|n| n.to_lowercase().contains("expir"))
        .collect();
    match warned.as_slice() {
        [] => KeyExpiry::None,
        [one] => date(one).map_or(KeyExpiry::Unreadable, |date| KeyExpiry::On { date }),
        _ => KeyExpiry::Unreadable,
    }
}

/// `None` : sûrement pas un jeu.
fn kind(title: &str, platform: KeyPlatform, bundle: bool) -> Option<KeyKind> {
    const OTHER: [&str; 12] = [
        "coupon",
        "magazine",
        "subscription",
        "abonnement",
        "ebook",
        "comics",
        "software",
        "logiciel",
        "license",
        "licence",
        "soundtrack",
        "membership",
    ];
    let title = title.to_lowercase();
    if title
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| OTHER.contains(&w))
    {
        None
    } else if platform == KeyPlatform::Unknown || bundle {
        Some(KeyKind::Unsure)
    } else {
        Some(KeyKind::Game)
    }
}

/// Suite de l'adresse après la bibliothèque : `content/<uuid>`, `group/<uuid>` ou `<uuid>`.
fn is_id(id: &str) -> bool {
    let uuid = id
        .strip_prefix("content/")
        .or(id.strip_prefix("group/"))
        .unwrap_or(id);
    uuid.len() == 36
        && uuid.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// `Ok(None)` : pas un jeu, non transmis.
fn item(row: &Row) -> Result<Option<HumbleItem>, StoreError> {
    let what = "ligne de la bibliothèque Humble";
    let Some(id) = row
        .path
        .strip_prefix("/home/library/")
        .filter(|id| is_id(id))
    else {
        return changed(what);
    };
    let mut labels: Vec<&str> = row.labels.iter().map(String::as_str).collect();
    let mut texts: Vec<&str> = row.texts.iter().map(String::as_str).collect();
    // L'icône peut aussi porter son nom en toutes lettres, avant le titre.
    while texts.len() > 1 && keys::platform(texts[0]).is_some() {
        labels.push(texts.remove(0));
    }
    let Some((title, more)) = texts.split_first() else {
        return changed(what);
    };
    labels.extend(more.iter().filter(|t| keys::platform(t).is_some()));
    let platforms: Vec<KeyPlatform> = labels.iter().filter_map(|l| keys::platform(l)).collect();
    let platform = match platforms.split_first() {
        Some((first, rest)) if rest.iter().all(|p| p == first) => *first,
        _ => KeyPlatform::Unknown,
    };
    let bundle = !id.starts_with("content/");
    let from = more
        .iter()
        .find(|t| keys::platform(t).is_none() && !t.to_lowercase().contains("expir"));
    let notes: Vec<&str> = more
        .iter()
        .copied()
        .chain(row.notes.iter().map(String::as_str))
        .collect();
    Ok(kind(title, platform, bundle).map(|kind| HumbleItem {
        id: HumbleItemId(id.to_owned()),
        title: (*title).to_owned(),
        from: from.map(|t| (*t).to_owned()),
        platform,
        expiry: expiry(&notes),
        kind,
        bundle,
        // Nom que Humble réserve aux jeux Blizzard sans clé. Ceux de GOG portent le nom ordinaire.
        keyless: labels
            .iter()
            .any(|l| l.trim().eq_ignore_ascii_case("blizzard (battle.net)")),
        owned: Known::Unknown,
    }))
}

pub(crate) struct Humble {
    desk: Desk,
    login: Login,
}

/// Le site est un paramètre pour que les tests jouent le parcours sur des pages locales.
struct Login(&'static Site);

impl Humble {
    pub fn new(browser: Arc<dyn Browser>) -> Self {
        Self::on(browser, &SITE)
    }

    pub fn on(browser: Arc<dyn Browser>, site: &'static Site) -> Self {
        Self {
            desk: Desk(browser),
            login: Login(site),
        }
    }

    async fn rows(&self, tab: &Tab, number: u32) -> Result<Seen, StoreError> {
        tab.read_steady(
            "liste de la bibliothèque Humble",
            Value::Null,
            ROWS_JS,
            |seen: &Seen| seen.ready(number),
        )
        .await
    }

    async fn read(&self, tab: &Tab) -> Result<Vec<HumbleItem>, StoreError> {
        let what = "action de lecture Humble";
        let args = json!({ "library": LIBRARY, "name": "filterUserLibrary" });
        let actions: Actions = tab.fetch(what, args, ACTION_JS).await?;
        check_status(actions.status)?;
        let Ok([action]) = <[String; 1]>::try_from(actions.ids) else {
            return changed(what);
        };
        tab.permit_action(action);
        tab.goto(self.login.page(LIBRARY)).await?;
        require_session(&self.login, tab).await?;
        let first = self.rows(tab, 1).await?;
        let pages = first.pages.iter().copied().max().unwrap_or(1).max(1);
        if pages > MAX_PAGES {
            return changed("nombre de pages Humble");
        }
        let mut seen: HashSet<String> = first.rows.iter().map(|r| r.path.clone()).collect();
        let mut rows = first.rows;
        for number in 2..=pages {
            sleep(BETWEEN_PAGES).await;
            let mut url = self.login.page(LIBRARY);
            url.set_query(Some(&format!("page={number}")));
            tab.goto(url).await?;
            let more = self.rows(tab, number).await?.rows;
            // Une page déjà lue ferait croire à une liste complète.
            if more.is_empty() || more.iter().any(|r| !seen.insert(r.path.clone())) {
                return changed("pagination Humble");
            }
            rows.extend(more);
        }
        let items: Result<Vec<_>, _> = rows.iter().map(item).collect();
        Ok(items?.into_iter().flatten().collect())
    }

    /// Clé ou lien affiché sur la fiche de ce jeu, et seulement sur elle.
    async fn revealed(&self, tab: &Tab, item: &HumbleItem) -> Option<Revealed> {
        let sheet: Sheet = tab.peek(&Value::Null, SHEET_JS).await?;
        if sheet.path != format!("{LIBRARY}/{}", item.id.0) {
            return None;
        }
        let code = keys::code(item.platform, sheet.keys);
        keys::link(item.platform, &sheet.links).or(code)
    }
}

impl Login {
    fn page(&self, path: &str) -> Url {
        let mut url = Url::parse("https://www.humblebundle.com/").expect("adresse constante");
        url.set_host(Some(self.0.host)).expect("hôte constant");
        url.set_path(path);
        url
    }
}

#[async_trait]
impl Session for Login {
    fn site(&self) -> &'static Site {
        self.0
    }

    fn login_url(&self) -> Url {
        Url::parse(LOGIN).expect("adresse constante")
    }

    fn home_url(&self) -> Url {
        self.page(LIBRARY)
    }

    async fn session(&self, tab: &Tab) -> Result<SessionStatus, StoreError> {
        let what = "session Humble";
        tab.read(what, Value::Null, SESSION_JS, |s: &Signs| {
            s.status().is_some()
        })
        .await?
        .status()
        .ok_or(StoreError::StoreChanged { what })
    }
}

#[async_trait]
impl Account for Humble {
    fn site(&self) -> SiteId {
        SiteId::Humble
    }

    async fn session(&self, account: &AccountId) -> Result<SessionStatus, StoreError> {
        self.desk.session(&self.login, account).await
    }

    async fn login(&self, account: &AccountId) -> Result<SessionStatus, StoreError> {
        self.desk.login(&self.login, account).await
    }

    async fn logout(&self, account: &AccountId) -> Result<(), StoreError> {
        self.desk.logout(&self.login, account).await
    }
}

#[async_trait]
impl KeyLibrary for Humble {
    async fn list(&self, account: &AccountId) -> Result<Vec<HumbleItem>, StoreError> {
        let still = self.login.page(STILL);
        let tab = self.desk.hidden(self.login.0, account, still).await?;
        let out = self.read(&tab).await;
        tab.close().await;
        // Un nombre ou une erreur constante : aucun titre.
        match &out {
            Ok(items) => tracing::info!("bibliothèque Humble : {} lignes", items.len()),
            Err(e) => tracing::warn!("bibliothèque Humble : {e}"),
        }
        out
    }

    async fn open_item(
        &self,
        account: &AccountId,
        item: &HumbleItem,
    ) -> Result<Option<Revealed>, StoreError> {
        if !is_id(&item.id.0) {
            return Err(StoreError::Internal("identifiant Humble invalide"));
        }
        let url = self.login.page(&format!("{LIBRARY}/{}", item.id.0));
        let tab = self.desk.shown(self.login.0, account, url).await?;
        let find = async {
            loop {
                sleep(LOOK).await;
                // Sans clé, il n'y a rien à lire : l'utilisateur finit sur la page.
                if !item.keyless
                    && let Some(key) = self.revealed(&tab, item).await
                {
                    break Some(key);
                }
            }
        };
        let out = tokio::select! {
            biased;
            () = tab.closed() => None,
            key = find => key,
        };
        tab.close().await;
        Ok(out)
    }
}
