//! Le trait `Store`, commun à toutes les boutiques.
//!
//! Chaque méthode ouvre une page, la confie au connecteur, puis la détruit quel que soit le
//! résultat. Si l'appel est abandonné, la destruction de [`Tab`] ferme la fenêtre.

use crate::tab::{Browser, Site, Tab, View};
use async_trait::async_trait;
use razzia_contracts::{
    offer::{AccountId, ActionReason, Offer, StoreId},
    store::*,
};
use std::{sync::Arc, time::Duration};
use tokio::time::sleep;
use url::Url;

pub(crate) const PATIENCE: Duration = Duration::from_secs(30);
const LOGIN_PATIENCE: Duration = Duration::from_secs(5);
const LOGIN_POLL: Duration = Duration::from_secs(3);
const LOGIN_LIMIT: Duration = Duration::from_secs(20 * 60);
/// WebView2 écrit les cookies sur le disque avec un léger retard.
const COOKIE_FLUSH: Duration = Duration::from_secs(6);

/// Ce qui est propre à une boutique. Reçoit une page déjà ouverte et ne la ferme jamais.
#[async_trait]
pub(crate) trait Connector: Send + Sync {
    fn site(&self) -> &'static Site;
    fn login_url(&self) -> Url;
    /// Page de départ pour lire la session.
    fn home_url(&self) -> Url;
    fn owns_url(&self, offer: &Offer) -> Result<Url, StoreError>;
    fn inspect_url(&self, offer: &Offer) -> Result<Url, StoreError>;
    fn claim_url(&self, offer: &Offer) -> Result<Url, StoreError>;
    fn settle_url(&self) -> Option<Url> {
        None
    }
    /// Page où l'utilisateur peut terminer lui-même.
    fn user_url(
        &self,
        offer: Option<&Offer>,
        reason: Option<ActionReason>,
    ) -> Result<Url, StoreError>;

    /// `Disconnected` seulement si la boutique le dit. Page illisible : erreur.
    async fn session(&self, tab: &Tab) -> Result<SessionStatus, StoreError>;
    async fn owns(&self, tab: &Tab, offer: &Offer) -> Result<Ownership, StoreError>;
    async fn inspect(&self, tab: &Tab, offer: &Offer) -> Result<Confirmation, StoreError>;
    async fn claim(
        &self,
        tab: &Tab,
        offer: &Offer,
        guard: &dyn ClaimGuard,
    ) -> Result<ClaimOutcome, StoreError>;
    async fn settle(&self, _tab: &Tab, _data: &RecoveryData) -> Result<(), StoreError> {
        Ok(())
    }
}

/// Erreur si la session n'est pas ouverte.
pub(crate) async fn require_session(c: &dyn Connector, tab: &Tab) -> Result<(), StoreError> {
    match c.session(tab).await? {
        SessionStatus::Connected => Ok(()),
        SessionStatus::Disconnected => Err(StoreError::Action(ActionReason::SessionExpired)),
    }
}

/// Pour le journal.
pub(crate) fn word(owned: &Result<Ownership, StoreError>) -> &'static str {
    match owned {
        Ok(Ownership::Owned) => "oui",
        Ok(Ownership::NotOwned) => "non",
        Err(_) => "inconnue",
    }
}

pub(crate) struct Shop<C> {
    browser: Arc<dyn Browser>,
    connector: C,
}

impl<C: Connector> Shop<C> {
    pub fn new(browser: Arc<dyn Browser>, connector: C) -> Self {
        Self { browser, connector }
    }

    async fn open(
        &self,
        account: &AccountId,
        url: Url,
        view: View,
        patience: Duration,
    ) -> Result<Tab, StoreError> {
        let site = self.connector.site();
        if !site.allows(&url) {
            return Err(StoreError::Internal("adresse hors de la boutique"));
        }
        let page = self.browser.open(site, account, url, view).await?;
        Ok(Tab::new(page, site, patience))
    }

    async fn hidden(&self, account: &AccountId, url: Url) -> Result<Tab, StoreError> {
        self.open(account, url, View::Hidden, PATIENCE).await
    }

    fn require_offer(&self, offer: &Offer) -> Result<(), StoreError> {
        if offer.store == self.connector.site().store {
            Ok(())
        } else {
            Err(StoreError::Internal("offre d'une autre boutique"))
        }
    }

    /// Attend que l'utilisateur se connecte. Captcha, 2FA et erreurs passagères sont à lui.
    async fn wait_for_login(&self, tab: &Tab) -> Result<SessionStatus, StoreError> {
        loop {
            sleep(LOGIN_POLL).await;
            if tab.google_refused() {
                return Err(StoreError::LoginRefused);
            }
            if self.connector.session(tab).await == Ok(SessionStatus::Connected) {
                sleep(COOKIE_FLUSH).await;
                return Ok(SessionStatus::Connected);
            }
        }
    }
}

#[async_trait]
impl<C: Connector> Store for Shop<C> {
    fn id(&self) -> StoreId {
        self.connector.site().store
    }

    async fn session(&self, account: &AccountId) -> Result<SessionStatus, StoreError> {
        // Jamais connecté : inutile de contacter la boutique à chaque contrôle.
        if !self.browser.knows(self.connector.site(), account)? {
            return Ok(SessionStatus::Disconnected);
        }
        let tab = self.hidden(account, self.connector.home_url()).await?;
        let out = self.connector.session(&tab).await;
        tab.close().await;
        out
    }

    async fn login(&self, account: &AccountId) -> Result<SessionStatus, StoreError> {
        let url = self.connector.login_url();
        let tab = self
            .open(account, url, View::Visible, LOGIN_PATIENCE)
            .await?;
        let out = tokio::select! {
            biased;
            () = tab.closed() => Err(StoreError::ClosedByUser),
            out = self.wait_for_login(&tab) => out,
            () = sleep(LOGIN_LIMIT) => Err(StoreError::Internal("connexion non terminée à temps")),
        };
        tab.close().await;
        out
    }

    async fn logout(&self, account: &AccountId) -> Result<(), StoreError> {
        self.browser.erase(self.connector.site(), account).await
    }

    async fn inspect(
        &self,
        account: &AccountId,
        offer: &Offer,
    ) -> Result<Confirmation, StoreError> {
        self.require_offer(offer)?;
        let tab = self
            .hidden(account, self.connector.inspect_url(offer)?)
            .await?;
        let out = self.connector.inspect(&tab, offer).await;
        tab.close().await;
        out
    }

    async fn owns(&self, account: &AccountId, offer: &Offer) -> Result<Ownership, StoreError> {
        self.require_offer(offer)?;
        if !self.browser.knows(self.connector.site(), account)? {
            return Err(StoreError::Action(ActionReason::SessionExpired));
        }
        let tab = self
            .hidden(account, self.connector.owns_url(offer)?)
            .await?;
        let out = self.connector.owns(&tab, offer).await;
        // Ce qui prouve un ajout : un mot, sans titre ni liste.
        tracing::info!(store = self.id().as_str(), "possession : {}", word(&out));
        tab.close().await;
        out
    }

    async fn claim(
        &self,
        account: &AccountId,
        offer: &Offer,
        guard: &dyn ClaimGuard,
    ) -> Result<ClaimOutcome, StoreError> {
        self.require_offer(offer)?;
        let tab = self
            .hidden(account, self.connector.claim_url(offer)?)
            .await?;
        let out = self.connector.claim(&tab, offer, guard).await;
        // Résultats et erreurs sont des constantes : aucun contenu de page.
        tracing::info!(store = self.id().as_str(), "tentative d'ajout : {out:?}");
        tab.close().await;
        out
    }

    async fn settle(&self, account: &AccountId, data: &RecoveryData) -> Result<(), StoreError> {
        let url = match self.connector.settle_url() {
            Some(url) if !data.toggles.is_empty() => url,
            _ => return Ok(()),
        };
        let tab = self.hidden(account, url).await?;
        let out = self.connector.settle(&tab, data).await;
        tab.close().await;
        out
    }

    async fn open_for_user(
        &self,
        account: &AccountId,
        offer: Option<&Offer>,
        reason: Option<ActionReason>,
    ) -> Result<(), StoreError> {
        if let Some(offer) = offer {
            self.require_offer(offer)?;
        }
        let url = self.connector.user_url(offer, reason)?;
        let tab = self.open(account, url, View::Visible, PATIENCE).await?;
        tab.closed().await;
        tab.close().await;
        Ok(())
    }
}
