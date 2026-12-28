//! File unique des demandes venues de Windows : zone de notification, notifications, seconde
//! instance, réseau, veille. Un seul consommateur, donc jamais deux ouvertures simultanées.

use crate::{
    tray,
    win32::signals::{self, Level},
    window::{self, Page},
};
use razzia_contracts::api::{AppApi, Phase, SystemSignal};
use std::{
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use tauri::AppHandle;
use tokio::sync::{
    mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    watch,
};

#[derive(Debug)]
pub enum Event {
    /// `None` : garder la page affichée si la fenêtre est déjà ouverte.
    Open(Option<Page>, Instant),
    CheckNow,
    TogglePause,
    /// Thème ou échelle de la barre des tâches.
    Appearance,
    Network(Level),
    Resumed,
    /// Session Windows verrouillée.
    Locked,
    Quit,
}

/// Global : les fonctions rappelées par Windows ne transportent pas d'état.
static EVENTS: OnceLock<UnboundedSender<Event>> = OnceLock::new();

pub fn channel() -> UnboundedReceiver<Event> {
    let (tx, rx) = unbounded_channel();
    let _ = EVENTS.set(tx);
    rx
}

pub fn send(event: Event) {
    if let Some(tx) = EVENTS.get() {
        let _ = tx.send(event);
    }
}

pub fn open(page: Option<Page>) {
    send(Event::Open(page, Instant::now()));
}

pub async fn run(app: AppHandle, api: Arc<dyn AppApi>, mut events: UnboundedReceiver<Event>) {
    if let Ok(snapshot) = api.get_snapshot().await {
        tray::update(&app, &snapshot);
        // Réinstallation avec données conservées : la clé Run a disparu, pas le réglage.
        if snapshot.settings.onboarding_done {
            crate::autostart::set(snapshot.settings.autostart);
        }
    }
    let (levels, settled) = watch::channel(None);
    tauri::async_runtime::spawn(watch_network(api.clone(), settled));

    while let Some(event) = events.recv().await {
        match event {
            Event::Open(page, asked) => {
                if let Err(error) = window::open(&app, page, asked).await {
                    tracing::error!(%error, "ouverture de la fenêtre");
                }
            }
            Event::CheckNow => report("vérifier maintenant", api.check_now().await),
            Event::TogglePause => {
                let paused = matches!(api.get_snapshot().await, Ok(s) if s.phase == Phase::Paused);
                report("pause", api.set_paused(!paused).await);
            }
            Event::Appearance => tray::redraw(&app),
            Event::Network(level) => drop(levels.send(Some(level))),
            Event::Resumed => {
                tracing::info!("sortie de veille");
                api.signal(SystemSignal::Resumed).await;
            }
            Event::Locked => {
                tracing::info!("session verrouillée");
                api.signal(SystemSignal::Locked).await;
            }
            Event::Quit => app.exit(0),
        }
    }
}

fn report(what: &str, result: Result<(), impl std::fmt::Display>) {
    if let Err(error) = result {
        tracing::warn!(%error, "{what}");
    }
}

/// Un changement de réseau arrive en rafale : on attend qu'il se stabilise.
async fn watch_network(api: Arc<dyn AppApi>, mut levels: watch::Receiver<Option<Level>>) {
    let mut previous = None;
    while levels.changed().await.is_ok() {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let Some(level) = *levels.borrow_and_update() else {
            continue;
        };
        if let Some(signal) = signals::network_signal(previous, level) {
            tracing::info!(?level, ?signal, "réseau");
            api.signal(signal).await;
        }
        previous = Some(level);
    }
}
