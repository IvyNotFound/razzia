//! Windows shell of Razzia: notification area, window, notifications and signals.
//! All the logic is behind `AppApi`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod about;
mod autostart;
mod client;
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
mod update;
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
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "started");

    let app = commands::register(tauri::Builder::default())
        .plugin(update::plugin())
        .setup(|app| {
            let app = app.handle();
            win32::set_app_id(paths::IDENTIFIER);
            let events = events::channel();
            tray::create(app)?;
            let api = connect::connect(app, Arc::new(shell::WindowsShell::new(app.clone())));
            app.manage(api.clone());
            win32::signals::start()?;
            tauri::async_runtime::spawn(events::run(app.clone(), api, events));
            // Started by hand, something must show. Started by Windows, stay quiet.
            if !std::env::args().any(|a| a == autostart::ARG) {
                events::open(None);
            }
            Ok(())
        })
        .on_window_event(|_, event| {
            if let WindowEvent::Destroyed = event {
                tauri::async_runtime::spawn(async {
                    // Gives WebView2 time to finish closing.
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    win32::trim_memory();
                });
            }
        })
        .build(tauri::generate_context!())
        .expect("Tauri failed to start");

    app.run(|app, event| match event {
        // Closing the last window does not stop the application.
        RunEvent::ExitRequested {
            api, code: None, ..
        } => api.prevent_exit(),
        // "Quit", end of the Windows session, or update by the installer.
        RunEvent::Exit => shut_down(app),
        _ => {}
    });
}

/// Lets `core` save its state before the process ends. Windows kills it after five seconds.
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
        tracing::info!(clean, "stopped");
    });
}
