//! Mise à jour de razzia : quand chercher, quoi annoncer, et quand installer sans rien couper.

use crate::{db::DbError, engine::Engine};
use chrono::{DateTime, TimeDelta, Utc};
use razzia_contracts::{
    api::*,
    update::{UPDATE_INTERVAL, UpdateError, UpdateStage, UpdateView, Updater},
};
use std::{sync::Arc, time::Duration};
use tokio::time::timeout;

const SEARCH_TIMEOUT: Duration = Duration::from_secs(60);
/// Filet de sécurité : contrôles et ajouts attendent pendant ce temps.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);

pub(crate) struct UpdateState {
    pub stage: UpdateStage,
    available: Option<String>,
    /// Prochaine recherche automatique.
    due: DateTime<Utc>,
    /// La dernière n'a pas atteint les releases : le retour du réseau la relance.
    missed: bool,
}

impl UpdateState {
    pub fn new(due: DateTime<Utc>) -> Self {
        Self {
            stage: UpdateStage::Idle,
            available: None,
            due,
            missed: false,
        }
    }

    /// Entre le clic et l'installation, rien ne commence : ni contrôle, ni ajout, ni fenêtre.
    pub fn blocks(&self) -> bool {
        matches!(
            self.stage,
            UpdateStage::Downloading | UpdateStage::Installing
        )
    }

    pub fn network_back(&mut self, now: DateTime<Utc>) {
        if std::mem::take(&mut self.missed) {
            self.due = now;
        }
    }
}

fn api_error(e: UpdateError) -> ApiError {
    match e {
        UpdateError::Network => ApiError::Offline,
        UpdateError::Refused => ApiError::UpdateRefused,
        UpdateError::Internal => ApiError::Internal,
    }
}

/// Recherche ou installation en cours. Tout reprend à la destruction, appel abandonné compris.
struct Busy<'a>(&'a Engine);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.state().update.stage = UpdateStage::Idle;
        self.0.wake.notify_one();
        self.0.update_wake.notify_one();
        self.0.publish();
    }
}

impl Engine {
    pub(crate) fn update_view(&self, state: &UpdateState) -> Option<UpdateView> {
        self.updater.as_ref()?;
        Some(UpdateView {
            current: self.version.clone(),
            available: state.available.clone(),
            stage: state.stage,
        })
    }

    /// Recherches automatiques, à côté de la boucle des contrôles : aucune n'attend l'autre.
    pub(crate) async fn watch_updates(&self) {
        let Some(updater) = &self.updater else {
            return;
        };
        while !self.stopping() {
            let now = self.clock.now();
            let next = {
                let s = self.state();
                let wanted = s.settings.search_updates && s.online && !s.update.blocks();
                wanted.then(|| s.update.due.max(s.hold_until))
            };
            match next {
                Some(at) if at <= now => {
                    match self.search(updater).await {
                        Ok(Some(version)) => self.announce(&version),
                        Ok(None) => {}
                        // Recherche demandée au même moment par l'utilisateur : la sienne suffit.
                        Err(ApiError::Busy) => self.update_wake.notified().await,
                        Err(e) => tracing::info!("recherche de mise à jour : {e}"),
                    }
                }
                Some(at) => {
                    let wait = (at - now).to_std().unwrap_or_default();
                    tokio::select! {
                        () = self.update_wake.notified() => {}
                        () = tokio::time::sleep(wait.max(Duration::from_millis(1))) => {}
                    }
                }
                None => self.update_wake.notified().await,
            }
        }
    }

    async fn search(&self, updater: &Arc<dyn Updater>) -> Result<Option<String>, ApiError> {
        {
            let mut s = self.state();
            if s.update.stage != UpdateStage::Idle {
                return Err(ApiError::Busy);
            }
            s.update.stage = UpdateStage::Searching;
        }
        let busy = Busy(self);
        self.publish();
        let found = timeout(SEARCH_TIMEOUT, updater.find())
            .await
            .unwrap_or(Err(UpdateError::Network));
        {
            let mut s = self.state();
            let interval = TimeDelta::from_std(UPDATE_INTERVAL).unwrap_or(TimeDelta::days(1));
            s.update.due = self.clock.now() + interval;
            s.update.missed = found == Err(UpdateError::Network);
            // Une panne ne fait pas oublier la version déjà trouvée.
            if let Ok(found) = &found {
                s.update.available = found.clone();
            }
        }
        drop(busy);
        found.map_err(api_error)
    }

    /// Une seule fois par version. Notée avant d'être dite : mieux vaut une annonce perdue que
    /// répétée.
    fn announce(&self, version: &str) {
        if !self.state().settings.onboarding_done {
            return;
        }
        match self.told(version) {
            Ok(true) => self.shell.notify(Notice::Update {
                version: version.into(),
            }),
            Ok(false) => {}
            Err(e) => tracing::error!("mise à jour non annoncée : {e}"),
        }
    }

    /// Vrai si cette version n'avait pas encore été notée.
    fn told(&self, version: &str) -> Result<bool, DbError> {
        if self.db.update_told()?.as_deref() == Some(version) {
            return Ok(false);
        }
        self.db.set_update_told(version)?;
        Ok(true)
    }

    pub(crate) async fn search_by_user(&self) -> Result<Option<String>, ApiError> {
        let updater = self.updater.as_ref().ok_or(ApiError::Internal)?;
        self.require_network()?;
        let found = self.search(updater).await?;
        // L'utilisateur la voit à l'écran : inutile de la lui annoncer ensuite.
        if let Some(version) = &found
            && let Err(e) = self.told(version)
        {
            tracing::error!("version vue non notée : {e}");
        }
        Ok(found)
    }

    pub(crate) async fn install(&self) -> Result<(), ApiError> {
        let updater = self.updater.as_ref().ok_or(ApiError::Internal)?;
        self.require_network()?;
        {
            // D'un seul tenant : un contrôle ou une fenêtre ne peut pas commencer entre les deux.
            let mut s = self.state();
            if s.update.stage != UpdateStage::Idle
                || s.manual
                || s.running.is_some()
                || !s.windows.is_empty()
            {
                return Err(ApiError::Busy);
            }
            if s.update.available.is_none() {
                return Err(ApiError::Internal);
            }
            s.update.stage = UpdateStage::Downloading;
        }
        let _busy = Busy(self);
        // Un clic dont on ignore encore l'effet : le prochain contrôle doit d'abord conclure.
        if self.db.open_attempt()?.is_some() {
            return Err(ApiError::ClaimPending);
        }
        // Interrompt une fiche en cours de chargement.
        self.wake.notify_one();
        self.publish();
        timeout(DOWNLOAD_TIMEOUT, updater.download())
            .await
            .unwrap_or(Err(UpdateError::Network))
            .map_err(api_error)?;
        // L'utilisateur a quitté pendant le téléchargement : ne pas relancer l'application.
        if self.stopping() {
            return Err(ApiError::Internal);
        }
        self.state().update.stage = UpdateStage::Installing;
        self.publish();
        self.db.flush()?;
        let updater = updater.clone();
        // Ne revient qu'en cas d'échec. Hors du runtime : l'arrêt de l'application en a besoin.
        let failed = tokio::task::spawn_blocking(move || updater.install()).await;
        let failed = failed.unwrap_or(UpdateError::Internal);
        tracing::error!("mise à jour non installée : {failed}");
        Err(api_error(failed))
    }
}
