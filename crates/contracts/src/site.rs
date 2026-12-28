//! Sites où l'utilisateur a un compte. Une boutique qui offre des jeux reste un [`StoreId`] :
//! Humble et Battle.net n'ont ni offre, ni mode, ni clic final.

use crate::{
    offer::{AccountId, StoreId},
    store::{SessionStatus, Store, StoreError},
};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::fmt;
use ts_rs::TS;

/// Un profil séparé par site. Les profils des boutiques gardent leur nom de dossier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum SiteId {
    Epic,
    Gog,
    Steam,
    Humble,
    BattleNet,
}

impl SiteId {
    pub const ALL: [SiteId; 5] = [
        SiteId::Epic,
        SiteId::Gog,
        SiteId::Steam,
        SiteId::Humble,
        SiteId::BattleNet,
    ];

    /// Valeur écrite en base, la même que dans le JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            SiteId::Epic => "epic",
            SiteId::Gog => "gog",
            SiteId::Steam => "steam",
            SiteId::Humble => "humble",
            SiteId::BattleNet => "battle_net",
        }
    }

    /// La boutique du même nom, si ce site offre des jeux.
    pub fn store(self) -> Option<StoreId> {
        match self {
            SiteId::Epic => Some(StoreId::Epic),
            SiteId::Gog => Some(StoreId::Gog),
            SiteId::Steam => Some(StoreId::Steam),
            SiteId::Humble | SiteId::BattleNet => None,
        }
    }
}

impl From<StoreId> for SiteId {
    fn from(store: StoreId) -> Self {
        match store {
            StoreId::Epic => SiteId::Epic,
            StoreId::Gog => SiteId::Gog,
            StoreId::Steam => SiteId::Steam,
        }
    }
}

impl fmt::Display for SiteId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// La connexion seule, avec les mêmes règles que celle d'une boutique. Toute [`Store`] en est une :
/// n'importe pas ce trait là où tu appelles `login` sur un type concret de boutique.
#[async_trait]
pub trait Account: Send + Sync {
    fn site(&self) -> SiteId;

    async fn session(&self, account: &AccountId) -> Result<SessionStatus, StoreError>;

    /// Ouvre la vraie page de connexion et attend. L'utilisateur saisit tout lui-même.
    async fn login(&self, account: &AccountId) -> Result<SessionStatus, StoreError>;

    /// Efface réellement le profil sur le disque.
    async fn logout(&self, account: &AccountId) -> Result<(), StoreError>;
}

#[async_trait]
impl<T: Store> Account for T {
    fn site(&self) -> SiteId {
        self.id().into()
    }

    async fn session(&self, account: &AccountId) -> Result<SessionStatus, StoreError> {
        Store::session(self, account).await
    }

    async fn login(&self, account: &AccountId) -> Result<SessionStatus, StoreError> {
        Store::login(self, account).await
    }

    async fn logout(&self, account: &AccountId) -> Result<(), StoreError> {
        Store::logout(self, account).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_and_its_store_share_their_name() {
        for store in StoreId::ALL {
            let site = SiteId::from(store);
            assert_eq!(site.store(), Some(store));
            assert_eq!(site.as_str(), store.as_str());
        }
        for site in [SiteId::Humble, SiteId::BattleNet] {
            assert_eq!(site.store(), None);
        }
    }
}
