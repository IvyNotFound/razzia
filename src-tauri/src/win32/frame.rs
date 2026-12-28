//! The window draws its own title bar. Windows keeps the shadow, the corners, snapping and resizing;
//! this file gives it back the border and the system menu.

use super::color;
use tauri::{WebviewWindow, webview::PlatformWebview};
use webview2_com::{
    ContextMenuRequestedEventHandler, Microsoft::Web::WebView2::Win32::ICoreWebView2_11,
};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, POINT, WPARAM},
        Graphics::{
            Dwm::{DWMWA_BORDER_COLOR, DwmSetWindowAttribute},
            Gdi::ClientToScreen,
        },
        UI::{
            HiDpi::GetDpiForWindow,
            WindowsAndMessaging::{
                EnableMenuItem, GetSystemMenu, HMENU, IsZoomed, MENU_ITEM_FLAGS, MF_BYCOMMAND,
                MF_ENABLED, MF_GRAYED, PostMessageW, SC_CLOSE, SC_MAXIMIZE, SC_MOVE, SC_RESTORE,
                SC_SIZE, SetMenuDefaultItem, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
                WM_SYSCOMMAND,
            },
        },
    },
    core::{Interface, Result},
};

/// Height of the bar at scale 1: `--bar` in `ui/src/base.css`.
const BAR: i32 = 34;

/// Discreet border, in the colour of the side panel (`--side`). Refused before Windows 11.
pub fn paint_border(window: HWND) -> Result<()> {
    let side = color(0x16, 0x17, 0x18);
    // SAFETY: this attribute expects a `COLORREF`. `side` lives during the call, Windows copies it, and
    // the announced size is its own. A stale `hwnd` returns an error.
    unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_BORDER_COLOR,
            (&raw const side).cast(),
            size_of::<COLORREF>() as u32,
        )
    }
}

/// A right click on the bar opens the system menu. Decided here, without giving the page anything.
pub fn watch_bar(window: &WebviewWindow) -> tauri::Result<()> {
    let target = window.clone();
    window.with_webview(move |webview| {
        if let Err(error) = watch(webview, target) {
            tracing::warn!(%error, "system menu");
        }
    })
}

fn watch(webview: PlatformWebview, window: WebviewWindow) -> Result<()> {
    let handler = ContextMenuRequestedEventHandler::create(Box::new(move |_, args| {
        let (Some(args), Ok(hwnd)) = (args, window.hwnd()) else {
            return Ok(());
        };
        let mut at = POINT::default();
        // SAFETY: called by WebView2 on the window's thread; `at` lives during both calls.
        let scale = unsafe {
            args.Location(&mut at)?;
            GetDpiForWindow(hwnd)
        };
        if !on_bar(at.y, scale) {
            return Ok(());
        }
        // SAFETY: same thread, `args` is valid during the event.
        unsafe { args.SetHandled(true)? };
        // The menu waits for the user: never during the WebView2 event. Going through a task
        // guarantees that the main thread takes it on its next turn.
        let window = window.clone();
        tauri::async_runtime::spawn(async move {
            let target = window.clone();
            let _ = window.run_on_main_thread(move || {
                if let Ok(hwnd) = target.hwnd() {
                    system_menu(hwnd, at);
                }
            });
        });
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: called by Tauri on the webview's thread. WebView2 keeps its own reference to `handler`
    // and releases it with the webview; `token` lives during the call.
    unsafe {
        webview
            .controller()
            .CoreWebView2()?
            .cast::<ICoreWebView2_11>()?
            .add_ContextMenuRequested(&handler, &mut token)
    }
}

fn on_bar(y: i32, dpi: u32) -> bool {
    (0..BAR * dpi as i32 / 96).contains(&y)
}

/// System menu at this place of the page. To be called on the window's thread.
fn system_menu(window: HWND, mut at: POINT) {
    // SAFETY: the menu belongs to the window, Windows frees it with it. `at` lives during the call.
    // `TrackPopupMenu` returns a command number or 0. A stale `hwnd` returns a null menu.
    unsafe {
        let menu = GetSystemMenu(window, false);
        if menu.is_invalid() || !ClientToScreen(window, &mut at).as_bool() {
            return;
        }
        prepare(menu, IsZoomed(window).as_bool());
        let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON;
        let command = TrackPopupMenu(menu, flags, at.x, at.y, None, window, None);
        if command.0 != 0 {
            let at = (at.y << 16) | (at.x & 0xffff);
            let _ = PostMessageW(
                Some(window),
                WM_SYSCOMMAND,
                WPARAM(command.0 as usize),
                LPARAM(at as isize),
            );
        }
    }
}

/// Same active items as an ordinary window.
fn prepare(menu: HMENU, maximized: bool) {
    let set = |command: u32, enabled: bool| {
        let state: MENU_ITEM_FLAGS = if enabled { MF_ENABLED } else { MF_GRAYED };
        // SAFETY: `menu` is valid during the call, no pointer is passed.
        let _ = unsafe { EnableMenuItem(menu, command, MF_BYCOMMAND | state) };
    };
    set(SC_RESTORE, maximized);
    set(SC_MOVE, !maximized);
    set(SC_SIZE, !maximized);
    set(SC_MAXIMIZE, !maximized);
    // SAFETY: same as above.
    let _ = unsafe { SetMenuDefaultItem(menu, SC_CLOSE, 0) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_follows_the_scale() {
        assert!(on_bar(0, 96) && on_bar(33, 96) && !on_bar(34, 96));
        assert!(on_bar(50, 144) && !on_bar(51, 144));
        assert!(!on_bar(-1, 96));
    }

    #[test]
    fn the_height_is_the_one_of_the_interface() {
        let css = include_str!("../../../ui/src/base.css");
        assert!(css.contains(&format!("--bar: {BAR}px;")));
    }
}
