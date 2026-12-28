//! Single queue of requests coming from Windows: notification area, notifications, second instance,
//! network, sleep. One consumer, so never two openings at once.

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
    /// `None`: keep the current page if the window is already open.
    Open(Option<Page>, Instant),
    CheckNow,
    TogglePause,
    /// Theme or scale of the taskbar.
    Appearance,
    Network(Level),
    Resumed,
    Quit,
}

/// Global: the functions called back by Windows carry no state.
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
        // Reinstalled with its data kept: the Run key is gone, the setting is not.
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
                    tracing::error!(%error, "opening the window");
                }
            }
            Event::CheckNow => report("check now", api.check_now().await),
            Event::TogglePause => {
                let paused = matches!(api.get_snapshot().await, Ok(s) if s.phase == Phase::Paused);
                report("pause", api.set_paused(!paused).await);
            }
            Event::Appearance => tray::redraw(&app),
            Event::Network(level) => drop(levels.send(Some(level))),
            Event::Resumed => {
                tracing::info!("resumed from sleep");
                api.signal(SystemSignal::Resumed).await;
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

/// A network change comes as a burst: wait until it settles.
async fn watch_network(api: Arc<dyn AppApi>, mut levels: watch::Receiver<Option<Level>>) {
    let mut previous = None;
    while levels.changed().await.is_ok() {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let Some(level) = *levels.borrow_and_update() else {
            continue;
        };
        if let Some(signal) = signals::network_signal(previous, level) {
            tracing::info!(?level, ?signal, "network");
            api.signal(signal).await;
        }
        previous = Some(level);
    }
}
