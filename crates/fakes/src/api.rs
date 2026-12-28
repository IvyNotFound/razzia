use crate::{
    details, lock,
    scenario::{self, Scenario},
};
use async_trait::async_trait;
use chrono::{TimeDelta, Utc};
use razzia_contracts::{api::*, offer::*};
use std::sync::{Arc, Mutex, MutexGuard};

/// `AppApi` en mémoire, pour l'interface et la lane `system`.
pub struct FakeApi {
    snapshot: Mutex<AppSnapshot>,
    history: Mutex<History>,
    /// État d'avant « Je l'ai ajouté ».
    declared: Mutex<Vec<OfferView>>,
    /// Offres écartées, avec leur place.
    dismissed: Mutex<Vec<(usize, OfferView)>>,
    shell: Option<Arc<dyn Shell>>,
}

impl FakeApi {
    pub fn new(scenario: Scenario, shell: Option<Arc<dyn Shell>>) -> Self {
        let now = Utc::now();
        Self {
            snapshot: Mutex::new(scenario.snapshot(now)),
            history: Mutex::new(scenario.history(now)),
            declared: Mutex::default(),
            dismissed: Mutex::default(),
            shell,
        }
    }

    fn state(&self) -> MutexGuard<'_, AppSnapshot> {
        self.snapshot.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn change(&self, f: impl FnOnce(&mut AppSnapshot)) {
        let snapshot = {
            let mut s = self.state();
            f(&mut s);
            s.clone()
        };
        if let Some(shell) = &self.shell {
            shell.snapshot_changed(&snapshot);
        }
    }
}

#[async_trait]
impl AppApi for FakeApi {
    async fn get_snapshot(&self) -> Result<AppSnapshot, ApiError> {
        Ok(self.state().clone())
    }

    async fn get_history(&self) -> Result<History, ApiError> {
        Ok(lock(&self.history).clone())
    }

    async fn check_now(&self) -> Result<(), ApiError> {
        if self.state().phase == Phase::Offline {
            return Err(ApiError::Offline);
        }
        self.change(|s| {
            let now = Utc::now();
            s.last_check_at = Some(now);
            s.next_check_at =
                Some(now + TimeDelta::minutes(s.settings.check_interval_minutes.into()));
        });
        Ok(())
    }

    async fn set_paused(&self, paused: bool) -> Result<(), ApiError> {
        self.change(|s| s.phase = if paused { Phase::Paused } else { Phase::Idle });
        Ok(())
    }

    async fn login(&self, store: StoreId) -> Result<(), ApiError> {
        self.set_account(store, AccountState::Connected);
        Ok(())
    }

    async fn logout(&self, store: StoreId) -> Result<(), ApiError> {
        self.set_account(store, AccountState::Disconnected);
        Ok(())
    }

    async fn open_offer(&self, offer: OfferId) -> Result<(), ApiError> {
        let (current, only_shown) = {
            let s = self.state();
            let current = s.current.iter().any(|o| o.id == offer);
            let upcoming = s.upcoming.iter().any(|o| o.id == offer);
            (current, upcoming)
        };
        if !current {
            let known = only_shown || lock(&self.history).items.iter().any(|i| i.id == offer);
            return if known {
                Ok(())
            } else {
                Err(ApiError::UnknownOffer)
            };
        }
        self.change(|s| {
            for o in s.current.iter_mut().filter(|o| o.id == offer) {
                (o.state, o.action, o.failure) = (OfferState::Acquired, None, None);
            }
        });
        Ok(())
    }

    async fn mark_owned(&self, offer: OfferId) -> Result<(), ApiError> {
        {
            let s = self.state();
            let known = s
                .current
                .iter()
                .find(|o| o.id == offer)
                .ok_or(ApiError::UnknownOffer)?;
            if known.state == OfferState::Claiming {
                return Err(ApiError::Busy);
            }
            let connected = s
                .accounts
                .iter()
                .any(|a| a.store == known.store && a.state == AccountState::Connected);
            if connected && s.settings.modes.get(known.store) != StoreMode::Notify {
                return Err(ApiError::Internal);
            }
        }
        self.change(|s| {
            let owned =
                |o: &OfferView| matches!(o.state, OfferState::Acquired | OfferState::AlreadyOwned);
            let mut current = s.current.iter_mut();
            if let Some(o) = current.find(|o| o.id == offer && !owned(o)) {
                lock(&self.declared).push(o.clone());
                (o.state, o.action, o.failure) = (OfferState::AlreadyOwned, None, None);
                o.declared = true;
                let mut history = lock(&self.history);
                history.items.insert(0, scenario::declared(o, Utc::now()));
                history.saved = scenario::saved(&history.items);
            }
        });
        Ok(())
    }

    async fn dismiss_offer(&self, offer: OfferId) -> Result<(), ApiError> {
        let mut result = Err(ApiError::UnknownOffer);
        self.change(|s| {
            let Some(place) = s.current.iter().position(|o| o.id == offer) else {
                return;
            };
            let known = &s.current[place];
            let connected = s
                .accounts
                .iter()
                .any(|a| a.store == known.store && a.state == AccountState::Connected);
            let by_hand = !connected || s.settings.modes.get(known.store) == StoreMode::Notify;
            result = match known.state {
                OfferState::Claiming => Err(ApiError::Busy),
                OfferState::ActionRequired | OfferState::Failed => Ok(()),
                OfferState::Detected | OfferState::Confirmed if by_hand => Ok(()),
                _ => Err(ApiError::Internal),
            };
            if result.is_ok() {
                lock(&self.dismissed).push((place, s.current.remove(place)));
            }
        });
        result
    }

    async fn restore_offer(&self, offer: OfferId) -> Result<(), ApiError> {
        let mut dismissed = lock(&self.dismissed);
        let known = dismissed.iter().position(|(_, o)| o.id == offer);
        let (place, known) = dismissed.remove(known.ok_or(ApiError::Internal)?);
        self.change(|s| s.current.insert(place.min(s.current.len()), known));
        Ok(())
    }

    async fn unmark_owned(&self, offer: OfferId) -> Result<(), ApiError> {
        let mut found = Err(ApiError::UnknownOffer);
        self.change(|s| {
            let Some(o) = s.current.iter_mut().find(|o| o.id == offer) else {
                return;
            };
            if !o.declared {
                found = Err(ApiError::Internal);
                return;
            }
            let mut before = lock(&self.declared);
            let known = before.iter().position(|b| b.id == offer);
            *o = match known {
                Some(i) => before.remove(i),
                None => OfferView {
                    state: OfferState::Confirmed,
                    declared: false,
                    ..o.clone()
                },
            };
            let mut history = lock(&self.history);
            history.items.retain(|i| i.id != offer);
            history.saved = scenario::saved(&history.items);
            found = Ok(());
        });
        found
    }

    /// Voir [`details::CASES`] : le jeu choisit la fiche.
    async fn get_details(&self, offer: OfferId) -> Result<GameDetails, ApiError> {
        let title = {
            let s = self.state();
            let offers = s.current.iter().chain(&s.upcoming);
            offers
                .map(|o| (&o.id, &o.title))
                .chain(lock(&self.history).items.iter().map(|i| (&i.id, &i.title)))
                .find(|(id, _)| **id == offer)
                .map(|(_, title)| title.clone())
                .ok_or(ApiError::UnknownOffer)?
        };
        let fake = details::of(&offer, &title);
        tokio::time::sleep(fake.delay).await;
        fake.answer
    }

    async fn save_settings(&self, settings: Settings) -> Result<(), ApiError> {
        if !(Settings::MIN_INTERVAL..=Settings::MAX_INTERVAL)
            .contains(&settings.check_interval_minutes)
        {
            return Err(ApiError::InvalidSettings);
        }
        if let Some(shell) = &self.shell {
            shell.set_autostart(settings.autostart);
        }
        self.change(|s| s.settings = settings);
        Ok(())
    }

    async fn search_update(&self) -> Result<Option<String>, ApiError> {
        if self.state().phase == Phase::Offline {
            return Err(ApiError::Offline);
        }
        let found = Some(scenario::NEXT_VERSION.to_owned());
        self.change(|s| {
            if let Some(update) = &mut s.update {
                update.available = found.clone();
            }
        });
        Ok(found)
    }

    /// N'installe rien : l'interface doit savoir montrer un refus.
    async fn install_update(&self) -> Result<(), ApiError> {
        match self.state().phase {
            Phase::Checking | Phase::Claiming => Err(ApiError::Busy),
            Phase::Offline => Err(ApiError::Offline),
            _ => Err(ApiError::UpdateRefused),
        }
    }

    async fn signal(&self, signal: SystemSignal) {
        match signal {
            SystemSignal::NetworkDown => self.change(|s| s.phase = Phase::Offline),
            SystemSignal::NetworkUp => self.change(|s| s.phase = Phase::Idle),
            SystemSignal::Resumed | SystemSignal::Shutdown => {}
        }
    }
}

impl FakeApi {
    fn set_account(&self, store: StoreId, state: AccountState) {
        self.change(|s| {
            for a in s.accounts.iter_mut().filter(|a| a.store == store) {
                a.state = state;
                a.checked_at = Some(Utc::now());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::details::{CASES, Case, SLOW};
    use tokio::time::Instant;

    #[tokio::test(start_paused = true)]
    async fn the_active_scenario_shows_every_kind_of_details() {
        let api = FakeApi::new(Scenario::Active, None);
        for (id, case) in CASES {
            let start = Instant::now();
            let answer = api.get_details(OfferId(id.into())).await;
            let slow = start.elapsed() >= SLOW;
            assert_eq!(slow, case == Case::Slow, "{id}");
            match case {
                Case::Failing => assert_eq!(answer, Err(ApiError::StoreChanged)),
                Case::Full | Case::Slow => assert_eq!(answer.unwrap().screenshots.len(), 6),
                Case::Partial => assert!(answer.unwrap().screenshots.is_empty()),
                Case::Empty => assert_eq!(answer.unwrap().description, None),
            }
        }
        let unknown = api.get_details(OfferId("epic:inconnue".into())).await;
        assert_eq!(unknown, Err(ApiError::UnknownOffer));
    }

    #[tokio::test]
    async fn a_declaration_counts_until_it_is_undone() {
        let api = FakeApi::new(Scenario::ActionRequired, None);
        let before = (api.get_snapshot().await, api.get_history().await);
        let id = OfferId("steam:turbo-taupe".into());
        api.change(|s| s.accounts[2].state = AccountState::Disconnected);
        let expired = api.get_snapshot().await;
        assert_eq!(api.unmark_owned(id.clone()).await, Err(ApiError::Internal));
        api.mark_owned(id.clone()).await.unwrap();
        let history = api.get_history().await.unwrap();
        assert!(history.items[0].id == id && history.items[0].declared);
        assert_eq!(history.saved[0].minor, 5497 + 1999);
        api.unmark_owned(id).await.unwrap();
        assert_eq!(
            (api.get_snapshot().await, api.get_history().await),
            (expired, before.1)
        );
    }

    #[tokio::test]
    async fn a_dismissed_offer_comes_back_in_its_place() {
        let api = FakeApi::new(Scenario::ActionRequired, None);
        let before = api.get_snapshot().await.unwrap();
        let ids = [1, 0].map(|i: usize| before.current[i].id.clone());
        for id in &ids {
            api.dismiss_offer(id.clone()).await.unwrap();
        }
        let left = api.get_snapshot().await.unwrap().current;
        assert!(left.iter().all(|o| !ids.contains(&o.id)));
        for id in ids.iter().rev() {
            api.restore_offer(id.clone()).await.unwrap();
        }
        assert_eq!(api.get_snapshot().await.unwrap(), before);
        let twice = api.restore_offer(ids[0].clone()).await;
        assert_eq!(twice, Err(ApiError::Internal));

        let api = FakeApi::new(Scenario::Active, None);
        let acquired = OfferId("epic:les-jardins-de-brume".into());
        assert_eq!(api.dismiss_offer(acquired).await, Err(ApiError::Internal));
    }
}
