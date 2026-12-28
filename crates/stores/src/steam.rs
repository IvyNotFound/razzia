//! Steam : connexion, possession et page d'activation. Aucun ajout automatique.
//!
//! La connexion ne sert qu'aux clés et à la possession. `claim` refuse toujours, connecté ou non :
//! l'offre reste signalée, et l'utilisateur fait le reste sur la page de `open_for_user`.

use crate::{
    activation::{self, Manner, known, only_match},
    shop::{Desk, Session, require_session},
    tab::{Browser, Site, Tab, check_status},
};
use async_trait::async_trait;
use razzia_contracts::{
    humble::{Activation, Filled, HeldKey, KeyPlatform, Known},
    offer::{AccountId, ActionReason, Offer, StoreId},
    site::SiteId,
    store::*,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use url::Url;

pub(crate) static SITE: Site = Site {
    id: SiteId::Steam,
    name: "Steam",
    host: "store.steampowered.com",
    allowed: &["steampowered.com", "steamcommunity.com"],
    blocked: &["checkout", "cart"],
    background: None,
    exception: None,
};

const HOME: &str = "/";
/// Page légère, qui porte les deux signes de session.
const ABOUT: &str = "/about/";
const LOGIN: &str = "/login/";
const NO_CLAIM: StoreError = StoreError::Internal("ajout sur Steam non proposé");

const ACTIVATION: Manner = Manner {
    platform: KeyPlatform::Steam,
    fill: true,
    checked: &[],
};

/// Deux indices indépendants. Seuls des booléens quittent la page, pas l'identifiant du compte.
pub(crate) const SESSION_JS: &str = r#"
let info = null;
try { info = JSON.parse(document.querySelector('[data-userinfo]').getAttribute('data-userinfo')).logged_in; } catch {}
const id = window.g_AccountID;
return { info: typeof info === 'boolean' ? info : null, id: typeof id === 'number' ? id > 0 : null };"#;

/// Seule la réponse pour ce jeu quitte la page, pas la bibliothèque.
pub(crate) const OWNED_JS: &str = r#"
const r = await get('/dynamicstore/userdata/?t=' + Date.now());
const owned = r.json?.rgOwnedApps;
return { status: r.status, owned: Array.isArray(owned) ? owned.map(String).includes(ARGS.id) : null };"#;

pub(crate) const SEARCH_JS: &str = r#"
const r = await get('/api/storesearch/?l=english&cc=FR&term=' + encodeURIComponent(ARGS.title), 'omit');
const items = r.json?.items;
return { status: r.status, games: Array.isArray(items) ? items.filter(i => i.type === 'app').map(i => [String(i.id), String(i.name)]) : null };"#;

#[derive(Deserialize)]
struct Signs {
    info: Option<bool>,
    id: Option<bool>,
}

impl Signs {
    fn status(&self) -> Option<SessionStatus> {
        match (self.info?, self.id?) {
            (true, true) => Some(SessionStatus::Connected),
            (false, false) => Some(SessionStatus::Disconnected),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
struct Owned {
    status: u16,
    owned: Option<bool>,
}

#[derive(Deserialize)]
struct Found {
    status: u16,
    games: Option<Vec<(String, String)>>,
}

/// Le site est un paramètre pour que les tests jouent le parcours sur des pages locales.
struct Door(&'static Site);

impl Door {
    fn page(&self, path: &str) -> Url {
        let mut url = Url::parse("https://store.steampowered.com/").expect("adresse constante");
        url.set_host(Some(self.0.host)).expect("hôte constant");
        url.set_path(path);
        url
    }

    async fn owned(&self, tab: &Tab, id: &str) -> Result<bool, StoreError> {
        let what = "bibliothèque Steam";
        let r: Owned = tab.fetch(what, json!({ "id": id }), OWNED_JS).await?;
        check_status(r.status)?;
        r.owned.ok_or(StoreError::StoreChanged { what })
    }
}

#[async_trait]
impl Session for Door {
    fn site(&self) -> &'static Site {
        self.0
    }

    fn login_url(&self) -> Url {
        self.page(LOGIN)
    }

    fn home_url(&self) -> Url {
        self.page(ABOUT)
    }

    async fn session(&self, tab: &Tab) -> Result<SessionStatus, StoreError> {
        let what = "session Steam";
        tab.read(what, Value::Null, SESSION_JS, |s: &Signs| {
            s.status().is_some()
        })
        .await?
        .status()
        .ok_or(StoreError::StoreChanged { what })
    }
}

pub(crate) struct Steam {
    desk: Desk,
    door: Door,
}

impl Steam {
    pub fn new(browser: Arc<dyn Browser>) -> Self {
        Self::on(browser, &SITE)
    }

    pub fn on(browser: Arc<dyn Browser>, site: &'static Site) -> Self {
        Self {
            desk: Desk(browser),
            door: Door(site),
        }
    }

    async fn title_owned(&self, tab: &Tab, title: &str) -> Result<Known, StoreError> {
        require_session(&self.door, tab).await?;
        let what = "recherche Steam";
        let r: Found = tab
            .fetch(what, json!({ "title": title }), SEARCH_JS)
            .await?;
        check_status(r.status)?;
        let games = r.games.ok_or(StoreError::StoreChanged { what })?;
        match only_match(title, &games) {
            Some(id) => self.door.owned(tab, id).await.map(known),
            None => Ok(Known::Unknown),
        }
    }
}

/// Un `appid`, et rien d'autre.
fn app_id(offer: &Offer) -> Result<&str, StoreError> {
    let id = offer.product_ref.as_str();
    let number = (1..=19).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit());
    if offer.store == StoreId::Steam && number {
        Ok(id)
    } else {
        Err(StoreError::Internal("offre Steam invalide"))
    }
}

#[async_trait]
impl Store for Steam {
    fn id(&self) -> StoreId {
        StoreId::Steam
    }

    async fn session(&self, account: &AccountId) -> Result<SessionStatus, StoreError> {
        self.desk.session(&self.door, account).await
    }

    async fn login(&self, account: &AccountId) -> Result<SessionStatus, StoreError> {
        self.desk.login(&self.door, account).await
    }

    async fn logout(&self, account: &AccountId) -> Result<(), StoreError> {
        self.desk.logout(&self.door, account).await
    }

    /// Les promotions Steam se confirment sans compte, dans `discovery`.
    async fn inspect(&self, _: &AccountId, _: &Offer) -> Result<Confirmation, StoreError> {
        Err(StoreError::Internal("page Steam non lue"))
    }

    async fn owns(&self, account: &AccountId, offer: &Offer) -> Result<Ownership, StoreError> {
        let id = app_id(offer)?;
        let home = self.door.home_url();
        let tab = self.desk.hidden(self.door.0, account, home).await?;
        let out = async {
            require_session(&self.door, &tab).await?;
            self.door.owned(&tab, id).await
        }
        .await;
        tab.close().await;
        out.map(|owned| {
            if owned {
                Ownership::Owned
            } else {
                Ownership::NotOwned
            }
        })
    }

    async fn claim(
        &self,
        _: &AccountId,
        _: &Offer,
        _: &dyn ClaimGuard,
    ) -> Result<ClaimOutcome, StoreError> {
        Err(NO_CLAIM)
    }

    async fn open_for_user(
        &self,
        account: &AccountId,
        offer: Option<&Offer>,
        reason: Option<ActionReason>,
    ) -> Result<(), StoreError> {
        let url = match offer {
            Some(offer) => self.door.page(&format!("/app/{}/", app_id(offer)?)),
            None if reason == Some(ActionReason::SessionExpired) => self.door.login_url(),
            None => self.door.page(HOME),
        };
        let tab = self.desk.shown(self.door.0, account, url).await?;
        tab.closed().await;
        tab.close().await;
        Ok(())
    }
}

#[async_trait]
impl Activation for Steam {
    async fn activate(&self, account: &AccountId, key: &HeldKey) -> Result<Filled, StoreError> {
        activation::activate(&self.desk, self.door.0, account, &ACTIVATION, key).await
    }

    async fn owns_title(&self, account: &AccountId, title: &str) -> Result<Known, StoreError> {
        let home = self.door.home_url();
        let tab = self.desk.hidden(self.door.0, account, home).await?;
        let out = self.title_owned(&tab, title).await;
        tab.close().await;
        out
    }
}
