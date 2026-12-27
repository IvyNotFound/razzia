//! La fenêtre n'existe que quand l'utilisateur la regarde. La fermer la détruit, et WebView2 avec.
#![allow(unsafe_code)]

use crate::paths;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, Manager, Theme, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    webview::{Color, NewWindowResponse, PageLoadEvent},
};
use windows::{
    Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    core::{HSTRING, w},
};

/// Seule fenêtre à qui `capabilities/main.json` ouvre les commandes.
pub const LABEL: &str = "main";
const BACKGROUND: Color = Color(20, 20, 20, 255);

/// Pages que les notifications savent ouvrir. L'interface lit `location.hash`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    History,
    Accounts,
}

impl Page {
    fn hash(self) -> &'static str {
        match self {
            Page::Home => "#/accueil",
            Page::History => "#/historique",
            Page::Accounts => "#/comptes",
        }
    }
}

/// Jamais depuis le fil principal : y créer une webview en réponse à un message de Windows
/// bloque l'application.
pub async fn open(app: &AppHandle, page: Option<Page>, asked: Instant) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(LABEL) {
        if reveal(&window, page).is_ok() {
            return Ok(());
        }
        // Rouverte juste après sa fermeture : Tauri connaît encore la fenêtre détruite.
        for _ in 0..100 {
            if app.get_webview_window(LABEL).is_none() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    create(app, page, asked)
}

fn reveal(window: &WebviewWindow, page: Option<Page>) -> tauri::Result<()> {
    // Seule question à laquelle une fenêtre détruite ne répond pas.
    window.is_visible()?;
    if let Some(page) = page {
        window.eval(format!("location.hash = '{}'", page.hash()))?;
    }
    window.unminimize()?;
    window.show()?;
    window.set_focus()
}

fn create(app: &AppHandle, page: Option<Page>, asked: Instant) -> tauri::Result<()> {
    let url = format!("index.html{}", page.unwrap_or(Page::Home).hash());
    let asked = Mutex::new(Some(asked));
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(url.into()))
        .title("razzia")
        .inner_size(1080.0, 720.0)
        .min_inner_size(900.0, 640.0)
        .center()
        .theme(Some(Theme::Dark))
        .background_color(BACKGROUND)
        .data_directory(paths::interface_dir())
        .general_autofill_enabled(false)
        .on_navigation(|url| {
            let local = is_local(url);
            if !local {
                open_in_browser(url);
            }
            local
        })
        .on_new_window(|url, _| {
            open_in_browser(&url);
            NewWindowResponse::Deny
        })
        .on_page_load(move |_, load| {
            if load.event() == PageLoadEvent::Finished
                && let Some(asked) = asked.lock().unwrap_or_else(|e| e.into_inner()).take()
            {
                tracing::info!(ms = asked.elapsed().as_millis() as u64, "fenêtre prête");
            }
        })
        .build()?;
    window.set_focus()
}

fn is_local(url: &Url) -> bool {
    url.scheme() == "http" && url.host_str() == Some("tauri.localhost") && url.port().is_none()
}

/// Le seul lien externe de l'application : GamerPower l'exige.
fn is_known_link(url: &Url) -> bool {
    url.scheme() == "https"
        && matches!(
            url.host_str(),
            Some("www.gamerpower.com" | "gamerpower.com")
        )
}

fn open_in_browser(url: &Url) {
    if !is_known_link(url) {
        tracing::warn!(host = url.host_str(), "lien externe refusé");
        return;
    }
    let url = HSTRING::from(url.as_str());
    unsafe { ShellExecuteW(None, w!("open"), &url, None, None, SW_SHOWNORMAL) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_local_window_stays_local() {
        let check = |url: &str| {
            let url = url.parse().unwrap();
            (is_local(&url), is_known_link(&url))
        };
        assert_eq!(
            check("http://tauri.localhost/index.html#/comptes"),
            (true, false)
        );
        assert_eq!(check("https://www.gamerpower.com/"), (false, true));
        for url in [
            "https://tauri.localhost/",
            "http://tauri.localhost:8080/",
            "http://tauri.localhost.evil.com/",
            "https://store.epicgames.com/",
            "http://www.gamerpower.com/",
            "https://www.gamerpower.com.evil.com/",
            "file:///C:/Windows/System32/calc.exe",
            "about:blank",
        ] {
            assert_eq!(check(url), (false, false), "{url}");
        }
    }
}
