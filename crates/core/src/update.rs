//! Update of razzia: when to search, what to announce, and when to install without cutting
//! anything.

use crate::{db::DbError, engine::Engine};
use chrono::{DateTime, TimeDelta, Utc};
use razzia_contracts::{
    api::*,
    update::{UPDATE_INTERVAL, UpdateError, UpdateStage, UpdateView, Updater},
};
use std::{sync::Arc, time::Duration};
use tokio::time::timeout;

const SEARCH_TIMEOUT: Duration = Duration::from_secs(60);
/// Safety net: checks and claims wait during this time.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);

pub(crate) struct UpdateState {
    pub stage: UpdateStage,
    available: Option<String>,
    /// Next automatic search.
    due: DateTime<Utc>,
    /// The last one did not reach the releases: the network coming back restarts it.
    missed: bool,
    /// Razzia may still install by itself: the search made at startup is not settled, and the user
    /// has started nothing.
    unattended: bool,
}

impl UpdateState {
    pub fn new(due: DateTime<Utc>) -> Self {
        Self {
            stage: UpdateStage::Idle,
            available: None,
            due,
            missed: false,
            unattended: true,
        }
    }

    /// The user is busy with Razzia: nothing installs by itself anymore until the next startup.
    pub fn leave_to_user(&mut self) {
        self.unattended = false;
    }

    /// From the start of the download to the installation, nothing starts: no check, no claim, no window.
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

pub(crate) async fn find(updater: &Arc<dyn Updater>) -> Result<Option<String>, UpdateError> {
    timeout(SEARCH_TIMEOUT, updater.find())
        .await
        .unwrap_or(Err(UpdateError::Network))
}

pub(crate) async fn download(updater: &Arc<dyn Updater>) -> Result<(), UpdateError> {
    timeout(DOWNLOAD_TIMEOUT, updater.download())
        .await
        .unwrap_or(Err(UpdateError::Network))
}

/// Comes back only on failure. Outside the runtime: the application's shutdown needs it.
pub(crate) async fn launch(updater: &Arc<dyn Updater>) -> UpdateError {
    let updater = updater.clone();
    let failed = tokio::task::spawn_blocking(move || updater.install()).await;
    let failed = failed.unwrap_or(UpdateError::Internal);
    tracing::error!("update not installed: {failed}");
    failed
}

pub(crate) fn api_error(e: UpdateError) -> ApiError {
    match e {
        UpdateError::Network => ApiError::Offline,
        UpdateError::Refused => ApiError::UpdateRefused,
        UpdateError::Internal => ApiError::Internal,
    }
}

/// Search or installation in progress. Everything resumes on drop, abandoned calls included.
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

    /// Automatic searches, beside the check loop: neither waits for the other.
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
                    let found = self.search(updater).await;
                    if let Ok(Some(version)) = &found {
                        self.install_at_startup(version).await;
                    }
                    // Later searches only announce.
                    self.state().update.leave_to_user();
                    match found {
                        Ok(Some(version)) => self.announce(&version),
                        Ok(None) => {}
                        // Search requested at the same time by the user: theirs is enough.
                        Err(ApiError::Busy) => self.update_wake.notified().await,
                        Err(e) => tracing::info!("update search: {e}"),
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

    /// Comes back when nothing was installed: the version is then announced as usual.
    async fn install_at_startup(&self, version: &str) {
        match self.db.update_tried() {
            Ok(tried) if tried.as_deref() != Some(version) => {}
            Ok(_) => return tracing::info!("update already tried once: left to the user"),
            Err(e) => return tracing::error!("update left to the user: {e}"),
        }
        loop {
            {
                let s = self.state();
                let allowed = s.update.unattended
                    && s.settings.install_updates
                    && s.settings.search_updates
                    && s.settings.onboarding_done
                    && s.online;
                if !allowed || self.stopping() {
                    return;
                }
            }
            match self.install(Some(version)).await {
                // The check that also runs at startup. Its end wakes us.
                Err(ApiError::Busy) => self.update_wake.notified().await,
                Err(e) => return tracing::warn!("automatic update not done: {e}"),
                Ok(()) => return,
            }
        }
    }

    /// First start of a version that Razzia installed by itself. Erased before being told: better an
    /// announcement lost than repeated.
    pub(crate) fn tell_installed(&self) {
        match self.db.update_tried() {
            Ok(Some(version)) if version == self.version => match self.db.set_update_tried("") {
                Ok(()) => self.shell.notify(Notice::Updated { version }),
                Err(e) => tracing::error!("installed update not announced: {e}"),
            },
            Ok(_) => {}
            Err(e) => tracing::error!("installed update not announced: {e}"),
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
        let found = find(updater).await;
        {
            let mut s = self.state();
            let interval = TimeDelta::from_std(UPDATE_INTERVAL).unwrap_or(TimeDelta::days(1));
            s.update.due = self.clock.now() + interval;
            s.update.missed = found == Err(UpdateError::Network);
            // A failure does not make us forget the version already found.
            if let Ok(found) = &found {
                s.update.available = found.clone();
            }
        }
        drop(busy);
        found.map_err(api_error)
    }

    /// Once per version. Recorded before being told: better an announcement lost than repeated.
    fn announce(&self, version: &str) {
        if !self.state().settings.onboarding_done {
            return;
        }
        match self.told(version) {
            Ok(true) => self.shell.notify(Notice::Update {
                version: version.into(),
            }),
            Ok(false) => {}
            Err(e) => tracing::error!("update not announced: {e}"),
        }
    }

    /// True if this version had not been recorded yet.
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
        self.state().update.leave_to_user();
        let found = self.search(updater).await?;
        // The user sees it on screen: no need to announce it afterwards.
        if let Some(version) = &found
            && let Err(e) = self.told(version)
        {
            tracing::error!("seen version not recorded: {e}");
        }
        Ok(found)
    }

    pub(crate) async fn install_by_user(&self) -> Result<(), ApiError> {
        self.state().update.leave_to_user();
        self.install(None).await
    }

    /// `automatic`: the version to record as tried before anything is downloaded, so that a failure,
    /// even a crash, is never repeated at each start.
    async fn install(&self, automatic: Option<&str>) -> Result<(), ApiError> {
        let updater = self.updater.as_ref().ok_or(ApiError::Internal)?;
        self.require_network()?;
        {
            // In one go: a check or a window cannot start between the two.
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
        // A click whose effect is still unknown: the next check must conclude first.
        match self.db.open_attempt() {
            Ok(None) => {}
            Ok(Some(_)) => return Err(ApiError::ClaimPending),
            // Became unreadable along the way: the new version may be the cure.
            Err(e) => tracing::error!("attempts unreadable before the update: {e}"),
        }
        if let Some(version) = automatic {
            self.db.set_update_tried(version)?;
            tracing::info!(version, "installing the update found at startup");
        }
        // Interrupts details being loaded.
        self.wake.notify_one();
        self.publish();
        download(updater).await.map_err(api_error)?;
        // The user quit during the download: do not restart the application.
        if self.stopping() {
            return Err(ApiError::Internal);
        }
        self.state().update.stage = UpdateStage::Installing;
        self.publish();
        if let Err(e) = self.db.flush() {
            tracing::warn!("database not flushed before the update: {e}");
        }
        Err(api_error(launch(updater).await))
    }
}
