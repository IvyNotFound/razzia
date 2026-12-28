//! Commandes de la fenêtre locale et signaux du système.

use crate::{
    check::bounded,
    db::{DbError, Next},
    engine::{Engine, Slot, marketing_left},
    schedule::WAKE_DELAY,
};
use async_trait::async_trait;
use razzia_contracts::{api::*, humble::*, money::Money, offer::*, site::SiteId, store::*};
use std::collections::BTreeMap;
use tokio::sync::MutexGuard;

impl From<DbError> for ApiError {
    fn from(e: DbError) -> Self {
        tracing::error!("base : {e}");
        match e {
            DbError::Transition { .. } | DbError::Missing => ApiError::Internal,
            _ => ApiError::Storage,
        }
    }
}

pub(crate) fn api_error(e: StoreError) -> ApiError {
    match e {
        StoreError::Network => ApiError::Offline,
        StoreError::ClosedByUser => ApiError::ClosedByUser,
        StoreError::LoginRefused => ApiError::LoginRefused,
        StoreError::StoreChanged { .. } => ApiError::StoreChanged,
        StoreError::Action(_) | StoreError::Internal(_) => ApiError::Internal,
    }
}

/// Boutique réservée à une fenêtre de l'utilisateur. Libérée à la destruction.
pub(crate) struct Window<'a> {
    engine: &'a Engine,
    store: StoreId,
    slot: &'a Slot,
    lock: Option<MutexGuard<'a, ()>>,
}

impl Drop for Window<'_> {
    fn drop(&mut self) {
        self.lock.take();
        let mut s = self.engine.state();
        s.windows.remove(&self.store);
        s.logins.remove(&self.store);
        if s.deferred.remove(&self.store) {
            s.known.insert(self.store);
            self.engine.wake.notify_one();
        }
    }
}

impl Engine {
    /// `Busy` si une fenêtre est déjà ouverte ; attend la fin d'un contrôle en cours.
    pub(crate) async fn window(&self, store: StoreId, login: bool) -> Result<Window<'_>, ApiError> {
        let slot = self.stores.get(&store).ok_or(ApiError::Internal)?;
        {
            let mut s = self.state();
            if !s.windows.insert(store) {
                return Err(ApiError::Busy);
            }
            if login {
                s.logins.insert(store);
            }
        }
        let mut window = Window {
            engine: self,
            store,
            slot,
            lock: None,
        };
        self.publish();
        window.lock = Some(slot.lock.lock().await);
        Ok(window)
    }

    pub(crate) fn require_network(&self) -> Result<(), ApiError> {
        if self.state().online {
            Ok(())
        } else {
            Err(ApiError::Offline)
        }
    }

    /// Les offres bloquées par la session repartent de `confirmed`.
    fn release_expired_session(&self, store: StoreId) -> Result<(), DbError> {
        for o in self.db.offers()? {
            if o.offer.store == store && o.action == Some(ActionReason::SessionExpired) {
                self.db
                    .transition(&o.offer.id, Next::Confirmed, None, self.clock.now())?;
            }
        }
        Ok(())
    }

    /// Un contrôle complet part aussitôt : la connexion prouve que le réseau répond.
    fn connected(&self, store: StoreId) -> Result<(), DbError> {
        let now = self.clock.now();
        self.db.set_account(store, AccountState::Connected, now)?;
        self.release_expired_session(store)?;
        {
            let mut s = self.state();
            s.full = true;
            s.hold_until = s.hold_until.min(now);
        }
        self.wake.notify_one();
        Ok(())
    }

    async fn visit_by_user(&self, slot: &Slot, id: &OfferId) -> Result<(), ApiError> {
        let load = || self.db.offer(id)?.ok_or(ApiError::UnknownOffer);
        let mut known = load()?;
        // La boutique est à nous : une offre encore `claiming` vient d'un arrêt brutal.
        if known.state == OfferState::Claiming
            && let Some(open) = self.db.open_attempt()?
        {
            if !self.resume(Some(slot), &known.offer, open).await? {
                return Ok(());
            }
            self.publish();
            known = load()?;
        }

        let marketing = known.unsettled.filter(|_| marketing_left(&known));
        let reason = match marketing {
            Some(_) => Some(ActionReason::MarketingOptOut),
            None => known.action,
        };
        let store = &slot.store;
        match store
            .open_for_user(&self.account, Some(&known.offer), reason)
            .await
        {
            Ok(()) | Err(StoreError::ClosedByUser) => {}
            Err(e) => return Err(api_error(e)),
        }
        if let Some(attempt) = marketing {
            self.settle(slot, attempt).await?;
            return Ok(());
        }
        if known.offer.kind == OfferKind::Mystery
            || matches!(known.state, OfferState::Acquired | OfferState::AlreadyOwned)
        {
            return Ok(());
        }
        if reason == Some(ActionReason::SessionExpired)
            && bounded(store.session(&self.account)).await == Ok(SessionStatus::Connected)
        {
            self.connected(known.offer.store)?;
        }
        match bounded(store.owns(&self.account, &known.offer)).await {
            Ok(Ownership::Owned) if known.state == OfferState::Expired => {
                self.db
                    .transition(id, Next::AlreadyOwned, None, self.clock.now())?;
                Ok(())
            }
            Ok(Ownership::Owned) => {
                self.acquired(slot, &known).await?;
                // L'utilisateur vient de le faire : inutile de le lui annoncer.
                self.db.mark_acquired_told(id, self.clock.now())?;
                Ok(())
            }
            Ok(Ownership::NotOwned) | Err(StoreError::Action(_)) => Ok(()),
            Err(e) => Err(api_error(e)),
        }
    }
}

#[async_trait]
impl AppApi for Engine {
    async fn get_snapshot(&self) -> Result<AppSnapshot, ApiError> {
        Ok(self.snapshot()?)
    }

    async fn get_history(&self) -> Result<History, ApiError> {
        let items = self.db.history()?;
        let mut saved: BTreeMap<String, u32> = BTreeMap::new();
        for price in items.iter().filter_map(|i| i.original_price.as_ref()) {
            let total = saved.entry(price.currency.clone()).or_default();
            *total = total.saturating_add(price.minor);
        }
        let saved = saved
            .into_iter()
            .map(|(currency, minor)| Money { minor, currency })
            .collect();
        Ok(History { items, saved })
    }

    async fn check_now(&self) -> Result<(), ApiError> {
        self.require_network()?;
        {
            let mut s = self.state();
            if s.manual || s.running.is_some() {
                return Err(ApiError::Busy);
            }
            s.manual = true;
        }
        self.wake.notify_one();
        self.publish();
        Ok(())
    }

    async fn set_paused(&self, paused: bool) -> Result<(), ApiError> {
        self.db.set_paused(paused)?;
        {
            let mut s = self.state();
            // Un contrôle manuel pendant la pause a pu confirmer des offres sans les ajouter.
            if s.paused && !paused {
                s.known.extend(StoreId::ALL);
            }
            s.paused = paused;
        }
        self.wake.notify_one();
        self.publish();
        Ok(())
    }

    async fn login(&self, site: SiteId) -> Result<(), ApiError> {
        let Some(store) = site.store() else {
            return self.login_extra(site).await;
        };
        self.require_network()?;
        let window = self.window(store, true).await?;
        let result = match window.slot.store.login(&self.account).await {
            Ok(SessionStatus::Connected) => self.connected(store).map_err(ApiError::from),
            Ok(SessionStatus::Disconnected) => Err(ApiError::ClosedByUser),
            Err(e) => Err(api_error(e)),
        };
        drop(window);
        self.publish();
        result
    }

    async fn logout(&self, site: SiteId) -> Result<(), ApiError> {
        let Some(store) = site.store() else {
            return self.logout_extra(site).await;
        };
        let window = self.window(store, false).await?;
        let result = match window.slot.store.logout(&self.account).await {
            Ok(()) => self
                .db
                .set_account(store, AccountState::Disconnected, self.clock.now())
                .and_then(|()| self.release_expired_session(store))
                .map_err(ApiError::from),
            Err(e) => Err(api_error(e)),
        };
        drop(window);
        self.publish();
        result
    }

    async fn open_offer(&self, offer: OfferId) -> Result<(), ApiError> {
        let store = self
            .db
            .offer(&offer)?
            .ok_or(ApiError::UnknownOffer)?
            .offer
            .store;
        self.require_network()?;
        let window = self.window(store, false).await?;
        let result = self.visit_by_user(window.slot, &offer).await;
        drop(window);
        self.publish();
        result
    }

    async fn mark_owned(&self, offer: OfferId) -> Result<(), ApiError> {
        let load = || self.db.offer(&offer)?.ok_or(ApiError::UnknownOffer);
        let store = load()?.offer.store;
        // Une tentative tient ce verrou du début à la fin. Une boutique peut ne pas avoir de
        // connecteur : aucune tentative n'y est possible.
        let _lock = match self.stores.get(&store) {
            Some(slot) => Some(slot.lock.try_lock().map_err(|_| ApiError::Busy)?),
            None => None,
        };
        let known = load()?;
        let connected = self
            .db
            .account(store)?
            .is_some_and(|(state, _)| state == AccountState::Connected);
        match known.state {
            // Interrompue par un arrêt brutal, pas encore reprise.
            OfferState::Claiming => return Err(ApiError::Busy),
            OfferState::Acquired | OfferState::AlreadyOwned => return Ok(()),
            _ if known.offer.kind == OfferKind::Mystery
                || (connected && self.mode(store) != StoreMode::Notify) =>
            {
                return Err(ApiError::Internal);
            }
            _ => {}
        }
        let now = self.clock.now();
        self.db
            .transition(&offer, Next::AlreadyOwned, Some("declared"), now)?;
        self.publish();
        Ok(())
    }

    async fn get_details(&self, offer: OfferId) -> Result<GameDetails, ApiError> {
        self.details(offer).await
    }

    async fn save_settings(&self, mut settings: Settings) -> Result<(), ApiError> {
        if !(Settings::MIN_INTERVAL..=Settings::MAX_INTERVAL)
            .contains(&settings.check_interval_minutes)
        {
            return Err(ApiError::InvalidSettings);
        }
        // L'accord est daté ici, une fois. Le rappel mensuel attend le sien.
        let known = self.state().settings.humble_consent_at;
        settings.humble_consent_at = settings
            .humble_enabled
            .then(|| known.unwrap_or_else(|| self.clock.now()));
        settings.humble_reminder = false;
        self.db.save_settings(&settings)?;
        if !settings.humble_enabled {
            self.humble.forget();
        }
        let autostart = settings.autostart;
        {
            let mut s = self.state();
            if s.settings.modes != settings.modes
                || s.settings.onboarding_done != settings.onboarding_done
            {
                s.full = true;
            }
            s.settings = settings;
        }
        self.shell.set_autostart(autostart);
        self.wake.notify_one();
        self.publish();
        Ok(())
    }

    async fn humble_list(&self, refresh: bool) -> Result<HumbleList, ApiError> {
        self.read_humble(refresh).await
    }

    async fn humble_open(&self, item: HumbleItemId) -> Result<Redeemed, ApiError> {
        self.redeem(item).await
    }

    async fn humble_copy_key(&self) -> Result<(), ApiError> {
        self.copy_key()
    }

    async fn humble_forget_key(&self) -> Result<(), ApiError> {
        self.humble.forget();
        self.publish();
        Ok(())
    }

    async fn humble_confirm(&self, item: HumbleItemId, arrived: bool) -> Result<(), ApiError> {
        self.confirm_humble(&item, arrived)
    }

    async fn signal(&self, signal: SystemSignal) {
        // La minuterie d'une clé ne compte pas le temps de veille.
        if matches!(
            signal,
            SystemSignal::Locked | SystemSignal::Resumed | SystemSignal::Shutdown
        ) {
            self.humble.forget();
        }
        let now = self.clock.now();
        {
            let mut s = self.state();
            match signal {
                SystemSignal::Resumed => s.hold_until = s.hold_until.max(now + WAKE_DELAY),
                SystemSignal::NetworkUp if !s.online => {
                    s.online = true;
                    s.hold_until = s.hold_until.max(now + WAKE_DELAY);
                    if !s.failing.is_empty() {
                        s.retry_at = Some(now);
                    }
                }
                SystemSignal::NetworkUp => {}
                SystemSignal::NetworkDown => {
                    s.online = false;
                    if std::mem::take(&mut s.manual) {
                        s.full = true;
                    }
                }
                SystemSignal::Locked => {}
                SystemSignal::Shutdown => {
                    self.stop.send_replace(true);
                }
            }
        }
        self.wake.notify_one();
        self.publish();
    }
}
