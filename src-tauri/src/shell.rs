use crate::{autostart, client, toast, tray, window};
use razzia_contracts::{
    api::{AppSnapshot, Notice, Phase, SNAPSHOT_EVENT, Shell},
    offer::StoreId,
    product::ProductRef,
};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter};

/// What `core` can ask of Windows. No method waits for the main thread.
pub struct WindowsShell {
    app: AppHandle,
    phase: Mutex<Option<Phase>>,
}

impl WindowsShell {
    pub fn new(app: AppHandle) -> Self {
        Self {
            app,
            phase: Mutex::default(),
        }
    }
}

impl Shell for WindowsShell {
    fn snapshot_changed(&self, snapshot: &AppSnapshot) {
        // Shows in the log when a check starts and ends. The budget script relies on it.
        let phase = Some(snapshot.phase);
        if std::mem::replace(
            &mut *self.phase.lock().unwrap_or_else(|e| e.into_inner()),
            phase,
        ) != phase
        {
            tracing::info!(phase = ?snapshot.phase, "state");
        }
        // Sent to the local window only: store pages do not receive it.
        if let Err(error) = self.app.emit_to(window::LABEL, SNAPSHOT_EVENT, snapshot) {
            tracing::warn!(%error, "snapshot event");
        }
        tray::update(&self.app, snapshot);
    }

    fn notify(&self, notice: Notice) {
        if let Err(error) = toast::show(&notice) {
            tracing::warn!(%error, "notification");
        }
    }

    fn set_autostart(&self, enabled: bool) {
        autostart::set(enabled);
    }

    fn client_installed(&self, store: StoreId) -> bool {
        client::installed(store)
    }

    fn open_client(&self, product: &ProductRef) -> bool {
        client::open(product)
    }
}
