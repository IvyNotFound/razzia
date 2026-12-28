use crate::{autostart, toast, tray, win32::clipboard, window};
use razzia_contracts::{
    api::{AppSnapshot, Notice, Phase, SNAPSHOT_EVENT, Shell},
    humble::{CLIPBOARD_LIFETIME, Revealed},
};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter};

/// Ce que `core` peut demander à Windows. Aucune méthode n'attend le fil principal.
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
        // Le journal montre ainsi quand un contrôle commence et finit. Les budgets s'en servent.
        let phase = Some(snapshot.phase);
        if std::mem::replace(
            &mut *self.phase.lock().unwrap_or_else(|e| e.into_inner()),
            phase,
        ) != phase
        {
            tracing::info!(phase = ?snapshot.phase, "état");
        }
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

    fn copy_key(&self, key: &Revealed) -> bool {
        clipboard::copy_secret(key.expose(), CLIPBOARD_LIFETIME)
    }
}
