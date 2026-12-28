//! Clés Humble Bundle : liste à la demande, puis fiche et page d'activation ouvertes pour
//! l'utilisateur. Une seule opération à la fois, hors de la boucle des contrôles.

use crate::{api::api_error, check::bounded, db::DbError, engine::Engine};
use razzia_contracts::{
    api::*,
    humble::*,
    site::SiteId,
    store::{SessionStatus, StoreError},
};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex, MutexGuard},
};

/// Connecteurs fournis par `razzia-stores`. Une plateforme sans page d'activation reste
/// utilisable : la clé se copie.
pub struct Humble {
    pub library: Arc<dyn KeyLibrary>,
    pub activations: Vec<Arc<dyn Activation>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Work {
    Task(HumbleTask),
    Account(SiteId),
}

#[derive(Default)]
pub(crate) struct Desk {
    parts: Option<Humble>,
    work: Mutex<Option<Work>>,
    key: Mutex<Option<(KeyReady, Arc<HeldKey>)>>,
}

impl Desk {
    pub fn new(parts: Option<Humble>) -> Self {
        Self {
            parts,
            ..Self::default()
        }
    }

    fn work(&self) -> MutexGuard<'_, Option<Work>> {
        self.work.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn key(&self) -> MutexGuard<'_, Option<(KeyReady, Arc<HeldKey>)>> {
        self.key.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Efface la clé, même si une page d'activation la tient encore.
    pub fn forget(&self) {
        if let Some((_, key)) = self.key().take() {
            key.erase();
        }
    }

    fn activation(&self, site: SiteId) -> Option<&Arc<dyn Activation>> {
        let all = self.parts.iter().flat_map(|p| &p.activations);
        all.into_iter().find(|a| a.site() == site)
    }
}

/// Opération en cours. Libérée à la destruction, appel abandonné compris.
struct Busy<'a>(&'a Engine);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        *self.0.humble.work() = None;
        self.0.publish();
    }
}

impl Engine {
    fn humble_enabled(&self) -> bool {
        self.state().settings.humble_enabled
    }

    fn library(&self) -> Result<&Arc<dyn KeyLibrary>, ApiError> {
        match &self.humble.parts {
            Some(parts) if self.humble_enabled() => Ok(&parts.library),
            _ => Err(ApiError::Internal),
        }
    }

    fn begin(&self, work: Work) -> Result<Busy<'_>, ApiError> {
        {
            let mut current = self.humble.work();
            if current.is_some() {
                return Err(ApiError::Busy);
            }
            *current = Some(work);
        }
        let busy = Busy(self);
        self.publish();
        Ok(busy)
    }

    pub(crate) fn humble_status(&self) -> HumbleStatus {
        let now = self.clock.now();
        let key = self.humble.key();
        HumbleStatus {
            task: match *self.humble.work() {
                Some(Work::Task(task)) => Some(task),
                _ => None,
            },
            key: key
                .as_ref()
                .filter(|(ready, _)| now < ready.expires_at)
                .map(|(ready, _)| ready.clone()),
        }
    }

    // --- Comptes ---

    /// Humble, puis Battle.net s'il a une page d'activation. Un compte encore connecté reste
    /// visible après la désactivation : l'utilisateur doit pouvoir l'effacer.
    pub(crate) fn extra_accounts(&self) -> Result<Vec<AccountView>, DbError> {
        let mut out = vec![];
        if self.humble.parts.is_none() {
            return Ok(out);
        }
        for site in [SiteId::Humble, SiteId::BattleNet] {
            if site == SiteId::BattleNet && self.humble.activation(site).is_none() {
                continue;
            }
            let (state, checked_at) = self
                .db
                .account(site)?
                .unwrap_or((AccountState::Disconnected, None));
            let linked = matches!(state, AccountState::Connected | AccountState::Expired);
            if linked || self.humble_enabled() {
                out.push(AccountView {
                    site,
                    state,
                    checked_at,
                    busy: *self.humble.work() == Some(Work::Account(site)),
                });
            }
        }
        Ok(out)
    }

    pub(crate) async fn login_extra(&self, site: SiteId) -> Result<(), ApiError> {
        self.library()?;
        self.require_network()?;
        let _busy = self.begin(Work::Account(site))?;
        let result = match site {
            SiteId::Humble => self.library()?.login(&self.account).await,
            _ => {
                let activation = self.humble.activation(site).ok_or(ApiError::Internal)?;
                activation.login(&self.account).await
            }
        };
        match result {
            Ok(SessionStatus::Connected) => {
                let now = self.clock.now();
                Ok(self.db.set_account(site, AccountState::Connected, now)?)
            }
            Ok(SessionStatus::Disconnected) => Err(ApiError::ClosedByUser),
            Err(e) => Err(api_error(e)),
        }
    }

    /// Possible aussi quand Humble est désactivé.
    pub(crate) async fn logout_extra(&self, site: SiteId) -> Result<(), ApiError> {
        let parts = self.humble.parts.as_ref().ok_or(ApiError::Internal)?;
        let _busy = self.begin(Work::Account(site))?;
        let result = match site {
            SiteId::Humble => {
                self.humble.forget();
                parts.library.logout(&self.account).await
            }
            _ => {
                let activation = self.humble.activation(site).ok_or(ApiError::Internal)?;
                activation.logout(&self.account).await
            }
        };
        result.map_err(api_error)?;
        if site == SiteId::Humble {
            self.db.clear_humble()?;
        }
        let now = self.clock.now();
        Ok(self.db.set_account(site, AccountState::Disconnected, now)?)
    }

    /// Une page qui réclame quoi que ce soit se règle dans la fenêtre de connexion.
    fn humble_error(&self, e: StoreError) -> Result<ApiError, DbError> {
        if !matches!(e, StoreError::Action(_)) {
            return Ok(api_error(e));
        }
        let known = self.db.account(SiteId::Humble)?.map(|(state, _)| state);
        let state = match known {
            Some(AccountState::Connected | AccountState::Expired) => AccountState::Expired,
            _ => AccountState::Disconnected,
        };
        let now = self.clock.now();
        self.db.set_account(SiteId::Humble, state, now)?;
        Ok(ApiError::Disconnected)
    }

    // --- Liste ---

    pub(crate) async fn read_humble(&self, refresh: bool) -> Result<HumbleList, ApiError> {
        let library = self.library()?;
        if refresh {
            self.require_network()?;
            let _busy = self.begin(Work::Task(HumbleTask::Listing))?;
            let items = match bounded(library.list(&self.account)).await {
                Ok(items) => items,
                Err(e) => return Err(self.humble_error(e)?),
            };
            let mut seen = HashSet::new();
            if !items
                .iter()
                .all(|i| !i.id.0.is_empty() && seen.insert(&i.id))
            {
                tracing::warn!("liste Humble incohérente");
                return Err(ApiError::StoreChanged);
            }
            let now = self.clock.now();
            self.db
                .set_account(SiteId::Humble, AccountState::Connected, now)?;
            self.db.save_humble_list(&items, now)?;
        }
        Ok(self.db.humble_list()?)
    }

    // --- Une clé ---

    pub(crate) async fn redeem(&self, id: HumbleItemId) -> Result<Redeemed, ApiError> {
        let library = self.library()?;
        let item = self
            .db
            .humble_entry(&id)?
            .ok_or(ApiError::UnknownOffer)?
            .item;
        self.require_network()?;
        let _busy = self.begin(Work::Task(HumbleTask::Opening))?;
        self.humble.forget();
        let key = match library.open_item(&self.account, &item).await {
            Ok(Some(key)) => key,
            Ok(None) | Err(StoreError::ClosedByUser) => return Ok(Redeemed::Nothing),
            Err(e) => return Err(self.humble_error(e)?),
        };
        // La révélation est définitive : une base en panne ne doit pas faire perdre la clé.
        let key = self.hold(&item, key);
        self.mark(&id, HumbleState::ToCheck);
        self.publish();

        let result = self.activate(&item, &key).await;
        if result == Redeemed::Owned {
            self.mark(&id, HumbleState::Owned);
            self.humble.forget();
        }
        Ok(result)
    }

    fn activation_mode(&self, platform: KeyPlatform) -> ActivationMode {
        self.state().settings.humble_activation.mode(platform)
    }

    fn mark(&self, id: &HumbleItemId, state: HumbleState) {
        if let Err(e) = self.db.set_humble_state(id, state, self.clock.now()) {
            tracing::error!("état Humble non enregistré : {e}");
        }
    }

    fn hold(&self, item: &HumbleItem, key: Revealed) -> Arc<HeldKey> {
        let key = Arc::new(HeldKey::new(key));
        let mode = self.activation_mode(item.platform);
        let ready = KeyReady {
            item: item.id.clone(),
            platform: item.platform,
            expires_at: self.clock.now() + KEY_LIFETIME,
            filled: (mode == ActivationMode::Copy).then_some(false),
        };
        *self.humble.key() = Some((ready, key.clone()));
        let late = Arc::downgrade(&key);
        tokio::spawn(async move {
            tokio::time::sleep(KEY_LIFETIME).await;
            if let Some(key) = late.upgrade() {
                key.erase();
            }
        });
        key
    }

    /// `Owned` si le jeu est relu dans la bibliothèque. Toute panne laisse la clé à copier.
    async fn activate(&self, item: &HumbleItem, key: &HeldKey) -> Redeemed {
        let site = item.platform.site();
        let page = site.and_then(|site| Some((site, self.humble.activation(site)?)));
        let Some((site, page)) = page else {
            self.set_filled(false);
            return Redeemed::ToCheck;
        };
        // Même profil que la boutique : un contrôle passe son tour et revient à la fermeture.
        let _window = match site.store() {
            Some(store) if self.stores.contains_key(&store) => {
                match self.window(store, false).await {
                    Ok(window) => Some(window),
                    Err(_) => {
                        self.set_filled(false);
                        return Redeemed::ToCheck;
                    }
                }
            }
            _ => None,
        };
        // Relu ici : le réglage a pu changer pendant l'attente.
        let fill = self.activation_mode(item.platform) == ActivationMode::Fill;
        let with = if fill {
            ActivateWith::Fill(key)
        } else {
            ActivateWith::Copy
        };
        let filled = page.activate(&self.account, with).await;
        self.set_filled(fill && filled == Ok(Filled::Yes));
        match filled {
            Ok(Filled::PaymentShown) => {
                tracing::warn!(%site, "activation : paiement affiché, page fermée");
                return Redeemed::PaymentShown;
            }
            // Sans accord pour cette plateforme, razzia n'y lit rien : l'utilisateur répondra.
            Ok(_) if fill => {}
            Ok(_) | Err(StoreError::ClosedByUser) => return Redeemed::ToCheck,
            Err(e) => {
                tracing::warn!(%site, "activation : {e}");
                return Redeemed::ToCheck;
            }
        }
        match bounded(page.owns_title(&self.account, &item.title)).await {
            Ok(Known::Yes) => Redeemed::Owned,
            _ => Redeemed::ToCheck,
        }
    }

    fn set_filled(&self, filled: bool) {
        if let Some((ready, _)) = self.humble.key().as_mut() {
            ready.filled = Some(filled);
        }
        self.publish();
    }

    pub(crate) fn copy_key(&self) -> Result<(), ApiError> {
        self.library()?;
        let now = self.clock.now();
        let held = self.humble.key();
        let copied = held
            .as_ref()
            .filter(|(ready, _)| now < ready.expires_at)
            .and_then(|(_, key)| key.read(|k| self.shell.copy_key(k)));
        match copied {
            Some(true) => Ok(()),
            Some(false) => Err(ApiError::Internal),
            None => Err(ApiError::KeyExpired),
        }
    }

    pub(crate) fn confirm_humble(&self, id: &HumbleItemId, arrived: bool) -> Result<(), ApiError> {
        self.library()?;
        if *self.humble.work() == Some(Work::Task(HumbleTask::Opening)) {
            return Err(ApiError::Busy);
        }
        self.db.humble_entry(id)?.ok_or(ApiError::UnknownOffer)?;
        let state = if arrived {
            HumbleState::Owned
        } else {
            HumbleState::Available
        };
        self.db.set_humble_state(id, state, self.clock.now())?;
        let same = self
            .humble
            .key()
            .as_ref()
            .is_some_and(|(r, _)| r.item == *id);
        if arrived && same {
            self.humble.forget();
        }
        self.publish();
        Ok(())
    }
}
