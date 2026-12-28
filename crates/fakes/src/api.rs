use crate::{details, humble, lock, scenario::Scenario};
use async_trait::async_trait;
use chrono::{TimeDelta, Utc};
use razzia_contracts::{api::*, humble::*, offer::*, site::SiteId};
use std::sync::{Arc, Mutex, MutexGuard};

/// `AppApi` en mémoire, pour l'interface et la lane `system`.
pub struct FakeApi {
    snapshot: Mutex<AppSnapshot>,
    history: History,
    humble: Mutex<HumbleList>,
    /// Réponse à une nouvelle lecture de la liste Humble.
    humble_error: Option<ApiError>,
    shell: Option<Arc<dyn Shell>>,
}

impl FakeApi {
    pub fn new(scenario: Scenario, shell: Option<Arc<dyn Shell>>) -> Self {
        let now = Utc::now();
        let (humble, humble_error) = humble::list(scenario, now);
        Self {
            humble: Mutex::new(humble),
            humble_error,
            snapshot: Mutex::new(scenario.snapshot(now)),
            history: scenario.history(now),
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
        Ok(self.history.clone())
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

    async fn login(&self, site: SiteId) -> Result<(), ApiError> {
        self.set_account(site, AccountState::Connected);
        Ok(())
    }

    async fn logout(&self, site: SiteId) -> Result<(), ApiError> {
        self.set_account(site, AccountState::Disconnected);
        Ok(())
    }

    async fn open_offer(&self, offer: OfferId) -> Result<(), ApiError> {
        if !self.state().current.iter().any(|o| o.id == offer) {
            return Err(ApiError::UnknownOffer);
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
                .any(|a| a.site == known.store.into() && a.state == AccountState::Connected);
            if connected && s.settings.modes.get(known.store) != StoreMode::Notify {
                return Err(ApiError::Internal);
            }
        }
        self.change(|s| {
            for o in s
                .current
                .iter_mut()
                .filter(|o| o.id == offer && o.state != OfferState::Acquired)
            {
                (o.state, o.action, o.failure) = (OfferState::AlreadyOwned, None, None);
            }
        });
        Ok(())
    }

    /// Voir [`details::CASES`] : le jeu choisit la fiche.
    async fn get_details(&self, offer: OfferId) -> Result<GameDetails, ApiError> {
        let title = {
            let s = self.state();
            let offers = s.current.iter().chain(&s.upcoming);
            offers
                .map(|o| (&o.id, &o.title))
                .chain(self.history.items.iter().map(|i| (&i.id, &i.title)))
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
        self.change(|s| {
            let known = s.settings.humble_consent_at;
            s.settings = settings;
            s.settings.humble_consent_at = s
                .settings
                .humble_enabled
                .then(|| known.unwrap_or_else(Utc::now));
        });
        Ok(())
    }

    async fn humble_list(&self, refresh: bool) -> Result<HumbleList, ApiError> {
        self.humble_enabled()?;
        if refresh {
            if let Some(error) = self.humble_error {
                return Err(error);
            }
            lock(&self.humble).read_at = Some(Utc::now());
        }
        Ok(lock(&self.humble).clone())
    }

    /// La clé apparaît aussitôt ; la fenêtre fictive se ferme deux secondes plus tard.
    async fn humble_open(&self, item: HumbleItemId) -> Result<Redeemed, ApiError> {
        self.humble_enabled()?;
        if self.state().humble.task.is_some() {
            return Err(ApiError::Busy);
        }
        let game = {
            let mut list = lock(&self.humble);
            let entry = list.entries.iter_mut().find(|e| e.item.id == item);
            let entry = entry.ok_or(ApiError::UnknownOffer)?;
            if !entry.item.keyless {
                entry.state = HumbleState::ToCheck;
            }
            entry.item.clone()
        };
        self.change(|s| {
            s.humble = HumbleStatus {
                task: Some(HumbleTask::Opening),
                key: (!game.keyless).then(|| KeyReady {
                    item,
                    platform: game.platform,
                    expires_at: Utc::now() + KEY_LIFETIME,
                    filled: None,
                }),
            }
        });
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        self.change(|s| {
            s.humble.task = None;
            if let Some(key) = &mut s.humble.key {
                key.filled = Some(game.platform != KeyPlatform::Unknown);
            }
        });
        Ok(if game.keyless {
            Redeemed::Nothing
        } else {
            Redeemed::ToCheck
        })
    }

    async fn humble_copy_key(&self) -> Result<(), ApiError> {
        self.humble_enabled()?;
        match &self.state().humble.key {
            Some(key) if Utc::now() < key.expires_at => Ok(()),
            _ => Err(ApiError::KeyExpired),
        }
    }

    async fn humble_forget_key(&self) -> Result<(), ApiError> {
        self.change(|s| s.humble.key = None);
        Ok(())
    }

    async fn humble_confirm(&self, item: HumbleItemId, arrived: bool) -> Result<(), ApiError> {
        self.humble_enabled()?;
        {
            let mut list = lock(&self.humble);
            let entry = list.entries.iter_mut().find(|e| e.item.id == item);
            entry.ok_or(ApiError::UnknownOffer)?.state = if arrived {
                HumbleState::Owned
            } else {
                HumbleState::Available
            };
        }
        self.change(|s| {
            if arrived && s.humble.key.as_ref().is_some_and(|k| k.item == item) {
                s.humble.key = None;
            }
        });
        Ok(())
    }

    async fn signal(&self, signal: SystemSignal) {
        match signal {
            SystemSignal::NetworkDown => self.change(|s| s.phase = Phase::Offline),
            SystemSignal::NetworkUp => self.change(|s| s.phase = Phase::Idle),
            SystemSignal::Resumed | SystemSignal::Locked | SystemSignal::Shutdown => {
                self.change(|s| s.humble.key = None);
            }
        }
    }
}

impl FakeApi {
    fn humble_enabled(&self) -> Result<(), ApiError> {
        match self.state().settings.humble_enabled {
            true => Ok(()),
            false => Err(ApiError::Internal),
        }
    }

    fn set_account(&self, site: SiteId, state: AccountState) {
        self.change(|s| {
            for a in s.accounts.iter_mut().filter(|a| a.site == site) {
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

    #[tokio::test(start_paused = true)]
    async fn every_humble_scenario_answers() {
        for (name, scenario) in Scenario::ALL {
            let api = FakeApi::new(scenario, None);
            let known = api.humble_list(false).await;
            if !scenario.uses_humble() {
                assert_eq!(known, Err(ApiError::Internal), "{name}");
                continue;
            }
            let entries = known.unwrap().entries.len();
            let read = api.humble_list(true).await.map(|l| l.entries.len());
            let copy = api.humble_copy_key().await;
            let (count, fresh, key) = match scenario {
                Scenario::HumbleEmpty => (0, Ok(0), Err(ApiError::KeyExpired)),
                Scenario::HumbleDisconnected => {
                    (0, Err(ApiError::Disconnected), Err(ApiError::KeyExpired))
                }
                Scenario::HumbleChanged => {
                    (9, Err(ApiError::StoreChanged), Err(ApiError::KeyExpired))
                }
                Scenario::HumbleKey => (9, Ok(9), Ok(())),
                _ => (9, Ok(9), Err(ApiError::KeyExpired)),
            };
            assert_eq!((entries, read, copy), (count, fresh, key), "{name}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_fake_key_goes_from_the_page_to_the_library() {
        let api = FakeApi::new(Scenario::Humble, None);
        let id = HumbleItemId("phare".into());
        assert_eq!(api.humble_open(id.clone()).await, Ok(Redeemed::ToCheck));
        api.humble_copy_key().await.unwrap();
        api.humble_confirm(id, true).await.unwrap();
        assert_eq!(api.humble_copy_key().await, Err(ApiError::KeyExpired));
        let list = api.humble_list(false).await.unwrap();
        assert_eq!(list.entries[0].state, HumbleState::Owned);
    }
}
