//! The window exists only while the user looks at it. Closing it destroys it, and WebView2 with it.

use crate::{
    client, paths,
    win32::{self, frame},
};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, Manager, Theme, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Wry,
    webview::{Color, NewWindowResponse, PageLoadEvent},
};

/// The only window that `capabilities/main.json` gives commands to.
pub const LABEL: &str = "main";
const BACKGROUND: Color = Color(30, 31, 33, 255);

/// Pages that notifications can open. The interface reads `location.hash`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    History,
    Accounts,
    Settings,
}

impl Page {
    fn hash(self) -> &'static str {
        match self {
            Page::Home => "#/accueil",
            Page::History => "#/historique",
            Page::Accounts => "#/comptes",
            Page::Settings => "#/reglages",
        }
    }
}

/// Never from the main thread: creating a webview there while answering a Windows message freezes
/// the application.
pub async fn open(app: &AppHandle, page: Option<Page>, asked: Instant) -> tauri::Result<()> {
    client::refresh();
    if let Some(window) = app.get_webview_window(LABEL) {
        if reveal(&window, page).is_ok() {
            return Ok(());
        }
        // Reopened right after closing: Tauri still knows the destroyed window.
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
    // The only question a destroyed window does not answer.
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
    let window = local(app, url)
        .center()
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
                tracing::info!(ms = asked.elapsed().as_millis() as u64, "window ready");
            }
        })
        .build()?;
    dress(&window)?;
    window.set_focus()
}

/// The local window, which the tests also open, hidden. Without decorations, the shadow keeps the
/// rounded corners, and Windows keeps snapping and resizing: the interface draws the bar.
pub fn local(app: &AppHandle, url: String) -> WebviewWindowBuilder<'_, Wry, AppHandle> {
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(url.into()))
        .title(paths::NAME)
        .decorations(false)
        .shadow(true)
        .inner_size(1080.0, 720.0)
        .min_inner_size(900.0, 640.0)
        .theme(Some(Theme::Dark))
        .background_color(BACKGROUND)
}

/// What Tauri cannot set.
pub fn dress(window: &WebviewWindow) -> tauri::Result<()> {
    if let Err(error) = frame::paint_border(window.hwnd()?) {
        // The border then keeps the colour chosen by Windows.
        tracing::warn!(%error, "window frame");
    }
    frame::watch_bar(window)
}

fn is_local(url: &Url) -> bool {
    url.scheme() == "http" && url.host_str() == Some("tauri.localhost") && url.port().is_none()
}

/// The only external link of the application: GamerPower requires it.
fn is_known_link(url: &Url) -> bool {
    url.scheme() == "https"
        && matches!(
            url.host_str(),
            Some("www.gamerpower.com" | "gamerpower.com")
        )
}

fn open_in_browser(url: &Url) {
    if !is_known_link(url) {
        tracing::warn!(host = url.host_str(), "external link refused");
        return;
    }
    if !win32::open_url(url.as_str()) {
        tracing::warn!("navigateur non ouvert");
    }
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
