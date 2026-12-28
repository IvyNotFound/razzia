//! Steam : détection et notification seulement (décision du 2026-12-27).
//!
//! Aucune connexion, aucune lecture de compte, aucun clic. `core` voit un compte non connecté et
//! se contente de signaler l'offre ; `open_for_user` montre la page, l'utilisateur fait le reste.

use crate::tab::{Browser, Site, View};
use async_trait::async_trait;
use razzia_contracts::{
    offer::{AccountId, ActionReason, Offer, StoreId},
    site::SiteId,
    store::*,
};
use std::sync::Arc;
use url::Url;

pub(crate) static SITE: Site = Site {
    id: SiteId::Steam,
    name: "Steam",
    host: "store.steampowered.com",
    allowed: &["steampowered.com", "steamcommunity.com"],
    blocked: &["checkout", "cart"],
    background: None,
};

const HOME: &str = "https://store.steampowered.com/";
const POSTPONED: StoreError = StoreError::Internal("connexion à Steam non proposée");
/// Sans compte, la boutique ne dit rien. `core` ne montre pas cette réponse comme une panne
/// quand l'utilisateur ferme la fenêtre du jeu.
const NO_ACCOUNT: StoreError = StoreError::Action(ActionReason::SessionExpired);

pub(crate) struct Steam(pub Arc<dyn Browser>);

#[async_trait]
impl Store for Steam {
    fn id(&self) -> StoreId {
        StoreId::Steam
    }

    async fn session(&self, _: &AccountId) -> Result<SessionStatus, StoreError> {
        Ok(SessionStatus::Disconnected)
    }

    async fn login(&self, _: &AccountId) -> Result<SessionStatus, StoreError> {
        Err(POSTPONED)
    }

    /// L'utilisateur a pu se connecter lui-même dans la fenêtre de `open_for_user`.
    async fn logout(&self, account: &AccountId) -> Result<(), StoreError> {
        self.0.erase(&SITE, account).await
    }

    async fn inspect(&self, _: &AccountId, _: &Offer) -> Result<Confirmation, StoreError> {
        Err(NO_ACCOUNT)
    }

    async fn owns(&self, _: &AccountId, _: &Offer) -> Result<Ownership, StoreError> {
        Err(NO_ACCOUNT)
    }

    async fn claim(
        &self,
        _: &AccountId,
        _: &Offer,
        _: &dyn ClaimGuard,
    ) -> Result<ClaimOutcome, StoreError> {
        Err(NO_ACCOUNT)
    }

    async fn open_for_user(
        &self,
        account: &AccountId,
        offer: Option<&Offer>,
        _: Option<ActionReason>,
    ) -> Result<(), StoreError> {
        let mut url = Url::parse(HOME).expect("adresse constante");
        if let Some(offer) = offer {
            let id = &offer.product_ref;
            let number = (1..=19).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit());
            if offer.store != StoreId::Steam || !number {
                return Err(StoreError::Internal("offre Steam invalide"));
            }
            url.set_path(&format!("/app/{id}/"));
        }
        let mut page = self.0.open(&SITE, account, url, View::Visible).await?;
        page.closed().await;
        page.close().await;
        Ok(())
    }
}
