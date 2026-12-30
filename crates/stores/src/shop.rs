//! The `Store` trait, common to all stores.
//!
//! Each method opens a page, hands it to the connector, then destroys it whatever the outcome. If
//! the call is abandoned, dropping [`Tab`] closes the window.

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
/// WebView2 writes cookies to disk slightly late.
const COOKIE_FLUSH: Duration = Duration::from_secs(6);

/// What is specific to a store. Receives a page that is already open and never closes it.
#[async_trait]
pub(crate) trait Connector: Send + Sync {
    fn site(&self) -> &'static Site;
    fn login_url(&self) -> Url;
    /// Starting page to read the session.
    fn home_url(&self) -> Url;
    fn owns_url(&self, offer: &Offer) -> Result<Url, StoreError>;
    fn inspect_url(&self, offer: &Offer) -> Result<Url, StoreError>;
    fn claim_url(&self, offer: &Offer) -> Result<Url, StoreError>;
    fn settle_url(&self) -> Option<Url> {
        None
    }
    /// Page where the user can finish by themselves.
    fn user_url(
        &self,
        offer: Option<&Offer>,
        reason: Option<ActionReason>,
    ) -> Result<Url, StoreError>;

    /// `Disconnected` only if the store says so. An unreadable page is an error.
    async fn session(&self, tab: &Tab) -> Result<SessionStatus, StoreError>;
    /// Tries once to reopen a session the store still remembers. True if it must be read again.
    /// Never called in front of the user, who logs in by themselves.
    async fn renew(&self, _tab: &Tab) -> Result<bool, StoreError> {
        Ok(false)
    }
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

/// Error if the session is not open.
pub(crate) async fn require_session(c: &dyn Connector, tab: &Tab) -> Result<(), StoreError> {
    match c.session(tab).await? {
        SessionStatus::Connected => Ok(()),
        SessionStatus::Disconnected => Err(StoreError::Action(ActionReason::SessionExpired)),
    }
}

/// For the log.
pub(crate) fn word(owned: &Result<Ownership, StoreError>) -> &'static str {
    match owned {
        Ok(Ownership::Owned) => "yes",
        Ok(Ownership::NotOwned) => "no",
        Err(_) => "unknown",
    }
}

/// For the log.
pub(crate) fn session_word(session: &Result<SessionStatus, StoreError>) -> &'static str {
    match session {
        Ok(SessionStatus::Connected) => "connected",
        Ok(SessionStatus::Disconnected) => "disconnected",
        Err(_) => "unknown",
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
            return Err(StoreError::Internal("address outside the store"));
        }
        let page = self.browser.open(site, account, url, view).await?;
        let tab = Tab::new(page, site, patience);
        // In front of the user, a page that is not ready yet is the normal state.
        Ok(if view == View::Visible {
            tab.quiet()
        } else {
            tab
        })
    }

    /// Session of an account the store has just called disconnected. Only a captcha or a code is
    /// worth reporting: any other trouble leaves it disconnected.
    async fn renewed(&self, tab: &Tab) -> Result<SessionStatus, StoreError> {
        match self.connector.renew(tab).await {
            Ok(true) => {
                tab.goto(self.connector.home_url()).await?;
                self.connector.session(tab).await
            }
            Err(e @ StoreError::Action(ActionReason::Captcha | ActionReason::TwoFactor)) => Err(e),
            _ => Ok(SessionStatus::Disconnected),
        }
    }

    async fn hidden(&self, account: &AccountId, url: Url) -> Result<Tab, StoreError> {
        self.open(account, url, View::Hidden, PATIENCE).await
    }

    fn require_offer(&self, offer: &Offer) -> Result<(), StoreError> {
        if offer.store == self.connector.site().store {
            Ok(())
        } else {
            Err(StoreError::Internal("offer from another store"))
        }
    }

    /// Waits for the user to log in. Captcha, 2FA and passing errors are theirs to handle.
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
        // Never logged in: no need to contact the store on every check.
        if !self.browser.knows(self.connector.site(), account)? {
            return Ok(SessionStatus::Disconnected);
        }
        let tab = self.hidden(account, self.connector.home_url()).await?;
        let mut out = self.connector.session(&tab).await;
        if out == Ok(SessionStatus::Disconnected) {
            out = self.renewed(&tab).await;
        }
        // One word: tells how long a login lasted, with no account and no session data.
        tracing::info!(
            store = self.id().as_str(),
            "session: {}",
            session_word(&out)
        );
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
            () = sleep(LOGIN_LIMIT) => Err(StoreError::Internal("login not finished in time")),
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
        // What proves a claim: one word, with no title and no list.
        tracing::info!(store = self.id().as_str(), "ownership: {}", word(&out));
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
        tab.tell_after_click().await;
        // Outcomes and errors are constants: no page content.
        tracing::info!(
            store = self.id().as_str(),
            "claim attempt: {out:?}{}",
            tab.end()
        );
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
