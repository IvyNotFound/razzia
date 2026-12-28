//! Enveloppe Windows de razzia : zone de notification, fenêtre, notifications et signaux.
//! Toute la logique est derrière `AppApi`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod commands;
mod connect;
mod events;
mod i18n;
#[cfg(test)]
mod isolation;
mod logs;
mod paths;
#[cfg(test)]
mod screens;
mod shell;
mod toast;
mod tray;
mod win32;
mod window;

use razzia_contracts::api::{AppApi, SystemSignal};
use std::{
    sync::{Arc, Once, mpsc},
    time::Duration,
};
use tauri::{AppHandle, Manager, RunEvent, WindowEvent};

fn main() {
    if !win32::instance::acquire() {
        return;
    }
    logs::init();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "démarrage");

    let app = commands::register(tauri::Builder::default())
        .setup(|app| {
            let app = app.handle();
            win32::set_app_id(paths::IDENTIFIER);
            let events = events::channel();
            tray::create(app)?;
            let api = connect::connect(app, Arc::new(shell::WindowsShell::new(app.clone())));
            app.manage(api.clone());
            win32::signals::start()?;
            tauri::async_runtime::spawn(events::run(app.clone(), api, events));
            // Lancé à la main, il faut montrer quelque chose. Lancé par Windows, rester discret.
            if !std::env::args().any(|a| a == autostart::ARG) {
                events::open(None);
            }
            Ok(())
        })
        .on_window_event(|_, event| {
            if let WindowEvent::Destroyed = event {
                tauri::async_runtime::spawn(async {
                    // Le temps que WebView2 finisse de s'arrêter.
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    win32::trim_memory();
                });
            }
        })
        .build(tauri::generate_context!())
        .expect("démarrage de Tauri");

    app.run(|app, event| match event {
        // La dernière fenêtre fermée n'arrête pas l'application.
        RunEvent::ExitRequested {
            api, code: None, ..
        } => api.prevent_exit(),
        // « Quitter », fin de session Windows ou mise à jour par l'installateur.
        RunEvent::Exit => shut_down(app),
        _ => {}
    });
}

/// Laisse `core` ranger son état avant la fin du processus. Windows tue après cinq secondes.
fn shut_down(app: &AppHandle) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let api = app.state::<Arc<dyn AppApi>>().inner().clone();
        let (done, wait) = mpsc::channel();
        tauri::async_runtime::spawn(async move {
            api.signal(SystemSignal::Shutdown).await;
            let _ = done.send(());
        });
        let clean = wait.recv_timeout(Duration::from_secs(3)).is_ok();
        toast::clear();
        // Son délai ne finira pas : une clé copiée part maintenant.
        win32::clipboard::forget();
        tracing::info!(clean, "arrêt");
    });
}
