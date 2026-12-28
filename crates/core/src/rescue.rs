//! Reduced mode, when the engine does not start: database unreadable, or written by a newer
//! version. Nothing is checked, added or written; only the update of razzia still works, since it
//! may bring the fix.

use crate::{
    schedule::STARTUP_DELAY,
    update::{api_error, download, find, launch},
};
use async_trait::async_trait;
use razzia_contracts::{
    api::*,
    offer::{OfferId, StoreId},
    update::{UPDATE_INTERVAL, Updater},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::Mutex;

pub struct Rescue {
    /// Why the engine did not start. Returned by every command except the update.
    error: ApiError,
    updater: Option<Arc<dyn Updater>>,
    shell: Arc<dyn Shell>,
    /// Version found. Held during a search or an installation: one at a time.
    found: Mutex<Option<String>>,
    stopping: AtomicBool,
}

impl Rescue {
    pub fn new(error: ApiError, updater: Option<Arc<dyn Updater>>, shell: Arc<dyn Shell>) -> Self {
        Self {
            error,
            updater,
            shell,
            found: Mutex::new(None),
            stopping: AtomicBool::new(false),
        }
    }

    /// Searches at startup, then every day. Without a database, the announcement comes back at each
    /// launch, and the setting that turns searches off is unknown.
    pub async fn run(&self) {
        if self.updater.is_none() {
            return;
        }
        let mut told = None;
        tokio::time::sleep(STARTUP_DELAY.to_std().unwrap_or_default()).await;
        loop {
            match self.search_update().await {
                Ok(Some(version)) if told.as_ref() != Some(&version) => {
                    self.shell.notify(Notice::Update {
                        version: version.clone(),
                    });
                    told = Some(version);
                }
                Ok(_) => {}
                Err(e) => tracing::info!("update search: {e}"),
            }
            tokio::time::sleep(UPDATE_INTERVAL).await;
        }
    }
}

#[async_trait]
impl AppApi for Rescue {
    async fn search_update(&self) -> Result<Option<String>, ApiError> {
        let updater = self.updater.as_ref().ok_or(ApiError::Internal)?;
        let mut found = self.found.try_lock().map_err(|_| ApiError::Busy)?;
        *found = find(updater).await.map_err(api_error)?;
        Ok(found.clone())
    }

    async fn install_update(&self) -> Result<(), ApiError> {
        let updater = self.updater.as_ref().ok_or(ApiError::Internal)?;
        let found = self.found.try_lock().map_err(|_| ApiError::Busy)?;
        if found.is_none() {
            return Err(ApiError::Internal);
        }
        download(updater).await.map_err(api_error)?;
        if self.stopping.load(Ordering::Relaxed) {
            return Err(ApiError::Internal);
        }
        Err(api_error(launch(updater).await))
    }

    async fn signal(&self, signal: SystemSignal) {
        if signal == SystemSignal::Shutdown {
            self.stopping.store(true, Ordering::Relaxed);
        }
    }

    async fn get_snapshot(&self) -> Result<AppSnapshot, ApiError> {
        Err(self.error)
    }
    async fn get_history(&self) -> Result<History, ApiError> {
        Err(self.error)
    }
    async fn check_now(&self) -> Result<(), ApiError> {
        Err(self.error)
    }
    async fn set_paused(&self, _: bool) -> Result<(), ApiError> {
        Err(self.error)
    }
    async fn login(&self, _: StoreId) -> Result<(), ApiError> {
        Err(self.error)
    }
    async fn logout(&self, _: StoreId) -> Result<(), ApiError> {
        Err(self.error)
    }
    async fn open_offer(&self, _: OfferId) -> Result<(), ApiError> {
        Err(self.error)
    }
    async fn mark_owned(&self, _: OfferId) -> Result<(), ApiError> {
        Err(self.error)
    }
    async fn unmark_owned(&self, _: OfferId) -> Result<(), ApiError> {
        Err(self.error)
    }
    async fn get_details(&self, _: OfferId) -> Result<GameDetails, ApiError> {
        Err(self.error)
    }
    async fn save_settings(&self, _: Settings) -> Result<(), ApiError> {
        Err(self.error)
    }
}
