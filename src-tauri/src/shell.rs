use crate::{autostart, toast, tray, window};
use razzia_contracts::api::{AppSnapshot, Notice, SNAPSHOT_EVENT, Shell};
use tauri::{AppHandle, Emitter};

/// Ce que `core` peut demander à Windows. Aucune méthode n'attend le fil principal.
pub struct WindowsShell {
    app: AppHandle,
}

impl WindowsShell {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl Shell for WindowsShell {
    fn snapshot_changed(&self, snapshot: &AppSnapshot) {
        // Adressé à la fenêtre locale : les pages des boutiques ne le reçoivent pas.
        if let Err(error) = self.app.emit_to(window::LABEL, SNAPSHOT_EVENT, snapshot) {
            tracing::warn!(%error, "événement snapshot");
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
}
