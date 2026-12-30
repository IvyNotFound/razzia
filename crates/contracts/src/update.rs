//! Update of razzia itself, from its GitHub releases.
//!
//! `core` decides when: a search at startup, then once a day at most. The version found at startup is
//! installed without a request, once, if the settings allow it; the others wait for the user. Never
//! while a check or a claim is running. `src-tauri` downloads, verifies the
//! signature and installs.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use ts_rs::TS;

/// Time between two automatic searches while the application runs.
pub const UPDATE_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum UpdateStage {
    Idle,
    Searching,
    /// Download and verification. No check or claim starts.
    Downloading,
    /// The application is about to close, then come back.
    Installing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct UpdateView {
    /// Running version.
    pub current: String,
    /// Newer version, found and not installed yet.
    pub available: Option<String>,
    pub stage: UpdateStage,
}

/// None of these errors is shown after an automatic search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum UpdateError {
    /// Offline, GitHub down or refusing, timeout or interrupted download.
    #[error("releases unreachable")]
    Network,
    /// Missing or wrong signature, damaged file, or signed version different from the announced
    /// one.
    #[error("update refused: invalid signature")]
    Refused,
    #[error("installation failed")]
    Internal,
}

/// Implemented by `src-tauri`, called by `core`. Absent from a trial build and from a program that
/// was not installed: nothing is searched for then.
#[async_trait]
pub trait Updater: Send + Sync {
    /// Version newer than the running one. `None`: the last release is not newer. Without any
    /// release, `None` too. GitHub reached but failing: `Network`.
    async fn find(&self) -> Result<Option<String>, UpdateError>;

    /// Downloads and verifies the version returned by `find`. Nothing is started or written.
    async fn download(&self) -> Result<(), UpdateError>;

    /// Starts the installation, then closes the application: returns only on failure. `core` has
    /// already put its state away as for [`crate::api::SystemSignal::Shutdown`]. Afterwards, the
    /// window opens only if it was open.
    fn install(&self) -> UpdateError;
}
