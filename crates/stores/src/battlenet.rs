//! Battle.net : connexion et page d'activation.
//!
//! Le contrat de Blizzard interdit de lire les informations du compte : la liste des jeux n'est
//! jamais demandée, et l'arrivée d'un jeu reste à confirmer par l'utilisateur.

use crate::{
    activation::{self, Manner},
    shop::{Desk, Session},
    tab::{Browser, Site, Tab},
};
use async_trait::async_trait;
use razzia_contracts::{
    humble::{Activation, Filled, HeldKey, KeyPlatform, Known},
    offer::AccountId,
    site::{Account, SiteId},
    store::{SessionStatus, StoreError},
};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;
use url::Url;

pub(crate) static SITE: Site = Site {
    id: SiteId::BattleNet,
    name: "Battle.net",
    host: "account.battle.net",
    allowed: &[
        "battle.net",
        "accounts.google.com",
        "appleid.apple.com",
        "facebook.com",
        "login.live.com",
        "account.sony.com",
        "accounts.nintendo.com",
        "steamcommunity.com",
    ],
    blocked: &[
        "checkout", "cart", "payment", "payments", "billing", "wallet", "balance",
    ],
    background: None,
    exception: Some(is_key_claim),
};

const VALIDATION: &str = "/shop/checkout/key-claim";
const VALIDATION_HOSTS: [&str; 6] = [
    "eu.checkout.battle.net",
    "us.checkout.battle.net",
    "kr.checkout.battle.net",
    "eu.battle.net",
    "us.battle.net",
    "kr.battle.net",
];

const ACTIVATION: Manner = Manner {
    platform: KeyPlatform::BattleNet,
    fill: true,
    checked: &VALIDATION_HOSTS,
};

/// Battle.net valide une clé sous une adresse de paiement. Seule celle-ci est ouverte, au mot près.
pub(crate) fn is_key_claim(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url
            .host_str()
            .is_some_and(|host| VALIDATION_HOSTS.contains(&host))
        && url.path() == VALIDATION
}

/// État de la session, tel que la page du compte le demande elle-même. Rien d'autre ne sort.
pub(crate) const SESSION_JS: &str = r#"
const r = await get('/api/');
const on = r.json?.authenticated;
return { status: r.status, on: typeof on === 'boolean' ? on : null };"#;

#[derive(Deserialize)]
struct Signs {
    status: u16,
    on: Option<bool>,
}

struct Door(&'static Site);

impl Door {
    fn page(&self, path: &str) -> Url {
        let mut url = Url::parse("https://account.battle.net/").expect("adresse constante");
        url.set_host(Some(self.0.host)).expect("hôte constant");
        url.set_path(path);
        url
    }
}

#[async_trait]
impl Session for Door {
    fn site(&self) -> &'static Site {
        self.0
    }

    fn login_url(&self) -> Url {
        self.page("/login")
    }

    fn home_url(&self) -> Url {
        self.page("/redeem")
    }

    async fn session(&self, tab: &Tab) -> Result<SessionStatus, StoreError> {
        let what = "session Battle.net";
        let r: Signs = tab.fetch(what, Value::Null, SESSION_JS).await?;
        match (r.status, r.on) {
            (200, Some(true)) => Ok(SessionStatus::Connected),
            (200 | 401, Some(false)) => Ok(SessionStatus::Disconnected),
            (500..=599, _) => Err(StoreError::Network),
            _ => Err(StoreError::StoreChanged { what }),
        }
    }
}

pub(crate) struct BattleNet {
    desk: Desk,
    door: Door,
}

impl BattleNet {
    pub fn new(browser: Arc<dyn Browser>) -> Self {
        Self::on(browser, &SITE)
    }

    pub fn on(browser: Arc<dyn Browser>, site: &'static Site) -> Self {
        Self {
            desk: Desk(browser),
            door: Door(site),
        }
    }
}

#[async_trait]
impl Account for BattleNet {
    fn site(&self) -> SiteId {
        SiteId::BattleNet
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
}

#[async_trait]
impl Activation for BattleNet {
    async fn activate(&self, account: &AccountId, key: &HeldKey) -> Result<Filled, StoreError> {
        activation::activate(&self.desk, self.door.0, account, &ACTIVATION, key).await
    }

    /// Jamais lu : aucune page n'est ouverte.
    async fn owns_title(&self, _: &AccountId, _: &str) -> Result<Known, StoreError> {
        Ok(Known::Unknown)
    }
}
