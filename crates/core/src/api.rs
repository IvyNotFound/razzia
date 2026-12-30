//! Commands of the local window and system signals.

use crate::{
    check::bounded,
    db::{DbError, Next, StoredOffer},
    engine::{Engine, Slot, marketing_left},
    schedule::{WAKE_DELAY, stale_at_wake},
};
use async_trait::async_trait;
use razzia_contracts::{api::*, money::Money, offer::*, product::ProductRef, store::*};
use std::collections::BTreeMap;
use tokio::sync::MutexGuard;

impl From<DbError> for ApiError {
    fn from(e: DbError) -> Self {
        tracing::error!("database: {e}");
        match e {
            DbError::Transition { .. } | DbError::Missing => ApiError::Internal,
            _ => ApiError::Storage,
        }
    }
}

fn api_error(e: StoreError) -> ApiError {
    match e {
        StoreError::Network => ApiError::Offline,
        StoreError::ClosedByUser => ApiError::ClosedByUser,
        StoreError::LoginRefused => ApiError::LoginRefused,
        StoreError::StoreChanged { .. } => ApiError::StoreChanged,
        StoreError::Action(_) | StoreError::Internal(_) => ApiError::Internal,
    }
}

/// Store reserved for a user window. Released on drop.
struct Window<'a> {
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
    /// `Busy` if a window is already open or during an update; waits for a running check to end.
    async fn window(&self, store: StoreId, login: bool) -> Result<Window<'_>, ApiError> {
        let slot = self.stores.get(&store).ok_or(ApiError::Internal)?;
        {
            let mut s = self.state();
            if s.update.blocks() || !s.windows.insert(store) {
                return Err(ApiError::Busy);
            }
            s.update.leave_to_user();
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

    /// An attempt holds this lock from start to end. A store may have no connector: no attempt is
    /// possible there.
    fn reserve(&self, store: StoreId) -> Result<Option<MutexGuard<'_, ()>>, ApiError> {
        match self.stores.get(&store) {
            Some(slot) => Ok(Some(slot.lock.try_lock().map_err(|_| ApiError::Busy)?)),
            None => Ok(None),
        }
    }

    pub(crate) fn require_network(&self) -> Result<(), ApiError> {
        if self.state().online {
            Ok(())
        } else {
            Err(ApiError::Offline)
        }
    }

    /// Razzia will add nothing by itself in this store: it is up to the user.
    fn by_hand(&self, store: StoreId) -> Result<bool, DbError> {
        let account = self.db.account(store)?;
        let connected = account.is_some_and(|(state, _)| state == AccountState::Connected);
        Ok(!connected || self.mode(store) == StoreMode::Notify)
    }

    /// Offers blocked by the session start again from `confirmed`.
    fn release_expired_session(&self, store: StoreId) -> Result<(), DbError> {
        for o in self.db.offers()? {
            // Dismissed: it must come back as it was. Once restored, the next check picks it up.
            if o.offer.store == store
                && !o.dismissed
                && o.action == Some(ActionReason::SessionExpired)
            {
                self.db
                    .transition(&o.offer.id, Next::Confirmed, None, self.clock.now())?;
            }
        }
        Ok(())
    }

    /// A full check starts at once: the login proves that the network answers.
    fn connected(&self, store: StoreId) -> Result<(), DbError> {
        let now = self.clock.now();
        self.db.set_account(store, AccountState::Connected, now)?;
        self.release_expired_session(store)?;
        {
            let mut s = self.state();
            s.full = true;
            s.hold_until = s.hold_until.min(now);
        }
        self.note_full(None);
        self.wake.notify_one();
        Ok(())
    }

    /// True if the store's client shows the game. Only when razzia has nothing to read again after
    /// the visit, or at Steam outside automatic mode, where the user adds the game themselves.
    fn shown_in_client(&self, known: &StoredOffer) -> bool {
        let offer = &known.offer;
        let owned = matches!(known.state, OfferState::Acquired | OfferState::AlreadyOwned)
            && !marketing_left(known);
        let upcoming = offer.starts_at.is_some_and(|at| at > self.clock.now());
        let by_hand = offer.store == StoreId::Steam && self.mode(StoreId::Steam) != StoreMode::Auto;
        if self.state().settings.open_in != OpenIn::Client
            || offer.kind == OfferKind::Mystery
            || !(owned || upcoming || by_hand)
            || !self.shell.client_installed(offer.store)
        {
            return false;
        }
        ProductRef::parse(offer.store, &offer.product_ref)
            .is_some_and(|product| self.shell.open_client(&product))
    }

    async fn visit_by_user(&self, slot: &Slot, id: &OfferId) -> Result<(), ApiError> {
        let load = || self.db.offer(id)?.ok_or(ApiError::UnknownOffer);
        let mut known = load()?;
        // The store is ours: an offer still `claiming` comes from a crash.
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
                // The user just did it: no need to announce it to them.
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
        let mut items = self.db.history()?;
        for item in &mut items {
            item.genre_codes = self.shelf.genres(&item.id);
        }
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
            if s.manual || s.running.is_some() || s.update.blocks() {
                return Err(ApiError::Busy);
            }
            s.manual = true;
            s.update.leave_to_user();
        }
        self.wake.notify_one();
        self.publish();
        Ok(())
    }

    async fn set_paused(&self, paused: bool) -> Result<(), ApiError> {
        self.db.set_paused(paused)?;
        {
            let mut s = self.state();
            // A manual check during the pause may have confirmed offers without adding them.
            if s.paused && !paused {
                s.known.extend(StoreId::ALL);
            }
            s.paused = paused;
        }
        self.wake.notify_one();
        self.publish();
        Ok(())
    }

    async fn login(&self, store: StoreId) -> Result<(), ApiError> {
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

    async fn logout(&self, store: StoreId) -> Result<(), ApiError> {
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
        let known = self.db.offer(&offer)?.ok_or(ApiError::UnknownOffer)?;
        if self.shown_in_client(&known) {
            return Ok(());
        }
        let store = known.offer.store;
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
        let _lock = self.reserve(store)?;
        let known = load()?;
        match known.state {
            // Interrupted by a crash, not resumed yet.
            OfferState::Claiming => return Err(ApiError::Busy),
            OfferState::Acquired | OfferState::AlreadyOwned => return Ok(()),
            _ if known.offer.kind == OfferKind::Mystery || !self.by_hand(store)? => {
                return Err(ApiError::Internal);
            }
            _ => {}
        }
        self.db.declare(&offer, self.clock.now())?;
        self.publish();
        Ok(())
    }

    async fn unmark_owned(&self, offer: OfferId) -> Result<(), ApiError> {
        let known = self.db.offer(&offer)?.ok_or(ApiError::UnknownOffer)?;
        let _lock = self.reserve(known.offer.store)?;
        if !self.db.undeclare(&offer, self.clock.now())? {
            return Err(ApiError::Internal);
        }
        self.publish();
        Ok(())
    }

    async fn dismiss_offer(&self, offer: OfferId) -> Result<(), ApiError> {
        let load = || self.db.offer(&offer)?.ok_or(ApiError::UnknownOffer);
        let store = load()?.offer.store;
        let _lock = self.reserve(store)?;
        let known = load()?;
        let allowed = match known.state {
            OfferState::Claiming => return Err(ApiError::Busy),
            OfferState::ActionRequired | OfferState::Failed => true,
            OfferState::Detected | OfferState::Confirmed => {
                known.offer.kind != OfferKind::Mystery && self.by_hand(store)?
            }
            OfferState::Acquired => marketing_left(&known),
            OfferState::AlreadyOwned | OfferState::Expired => false,
        };
        if !allowed {
            return Err(ApiError::Internal);
        }
        self.db.dismiss(&offer, self.clock.now())?;
        self.publish();
        Ok(())
    }

    /// Without waiting for a running check: it ignores the offer until the next one.
    async fn restore_offer(&self, offer: OfferId) -> Result<(), ApiError> {
        self.db.offer(&offer)?.ok_or(ApiError::UnknownOffer)?;
        if !self.db.restore(&offer, self.clock.now())? {
            return Err(ApiError::Internal);
        }
        self.publish();
        Ok(())
    }

    async fn get_details(&self, offer: OfferId) -> Result<GameDetails, ApiError> {
        self.details(offer).await
    }

    async fn save_settings(&self, settings: Settings) -> Result<(), ApiError> {
        if !(Settings::MIN_INTERVAL..=Settings::MAX_INTERVAL)
            .contains(&settings.check_interval_minutes)
        {
            return Err(ApiError::InvalidSettings);
        }
        self.db.save_settings(&settings)?;
        let autostart = settings.autostart;
        let changed = {
            let mut s = self.state();
            let changed = s.settings.modes != settings.modes
                || s.settings.include_dlc != settings.include_dlc
                || s.settings.onboarding_done != settings.onboarding_done;
            s.full |= changed;
            if !s.settings.search_updates {
                // The search this may start is not the one of the startup.
                s.update.leave_to_user();
            }
            s.settings = settings;
            changed
        };
        // The request holds even if Razzia stops before checking.
        if changed {
            self.note_full(None);
        }
        self.shell.set_autostart(autostart);
        self.wake.notify_one();
        self.update_wake.notify_one();
        self.publish();
        Ok(())
    }

    async fn search_update(&self) -> Result<Option<String>, ApiError> {
        self.search_by_user().await
    }

    async fn install_update(&self) -> Result<(), ApiError> {
        self.install_by_user().await
    }

    async fn signal(&self, signal: SystemSignal) {
        let now = self.clock.now();
        {
            let mut s = self.state();
            match signal {
                SystemSignal::Resumed => {
                    s.hold_until = s.hold_until.max(now + WAKE_DELAY);
                    if !s.paused && s.running.is_none() && stale_at_wake(s.last_full, now) {
                        s.full = true;
                    }
                }
                SystemSignal::NetworkUp if !s.online => {
                    s.online = true;
                    s.hold_until = s.hold_until.max(now + WAKE_DELAY);
                    s.update.network_back(now);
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
                SystemSignal::Shutdown => {
                    self.stop.send_replace(true);
                }
            }
        }
        self.update_wake.notify_one();
        self.wake.notify_one();
        self.publish();
    }
}
