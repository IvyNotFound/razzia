//! La fenêtre dessine sa propre barre de titre. Windows garde l'ombre, les coins, l'ancrage et le
//! redimensionnement ; ce fichier lui rend le contour et le menu système.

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

/// Hauteur de la barre à l'échelle 1 : `--bar` dans `ui/src/base.css`.
const BAR: i32 = 34;

/// Contour discret, de la couleur du volet (`--side`). Refusé avant Windows 11.
pub fn paint_border(window: HWND) -> Result<()> {
    let side = color(0x16, 0x17, 0x18);
    // SAFETY: cet attribut attend un `COLORREF`. `side` vit pendant l'appel, Windows la copie, et la
    // taille annoncée est la sienne. Un `hwnd` périmé rend une erreur.
    unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_BORDER_COLOR,
            (&raw const side).cast(),
            size_of::<COLORREF>() as u32,
        )
    }
}

/// Un clic droit sur la barre ouvre le menu système. Décidé ici, sans rien ouvrir à la page.
pub fn watch_bar(window: &WebviewWindow) -> tauri::Result<()> {
    let target = window.clone();
    window.with_webview(move |webview| {
        if let Err(error) = watch(webview, target) {
            tracing::warn!(%error, "menu système");
        }
    })
}

fn watch(webview: PlatformWebview, window: WebviewWindow) -> Result<()> {
    let handler = ContextMenuRequestedEventHandler::create(Box::new(move |_, args| {
        let (Some(args), Ok(hwnd)) = (args, window.hwnd()) else {
            return Ok(());
        };
        let mut at = POINT::default();
        // SAFETY: appelé par WebView2 sur le fil de la fenêtre ; `at` vit pendant les deux appels.
        let scale = unsafe {
            args.Location(&mut at)?;
            GetDpiForWindow(hwnd)
        };
        if !on_bar(at.y, scale) {
            return Ok(());
        }
        // SAFETY: même fil, `args` est valide pendant l'événement.
        unsafe { args.SetHandled(true)? };
        // Le menu attend l'utilisateur : jamais pendant l'événement de WebView2. Passer par une tâche
        // garantit que le fil principal le prendra à son prochain tour.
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
    // SAFETY: appelé par Tauri sur le fil de la webview. WebView2 garde sa propre référence sur
    // `handler` et la rend avec la webview ; `token` vit pendant l'appel.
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

/// Menu système à cet endroit de la page. À appeler sur le fil de la fenêtre.
fn system_menu(window: HWND, mut at: POINT) {
    // SAFETY: le menu appartient à la fenêtre, Windows le libère avec elle. `at` vit pendant l'appel.
    // `TrackPopupMenu` rend un numéro de commande ou 0. Un `hwnd` périmé rend un menu nul.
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

/// Mêmes lignes actives que sur une fenêtre ordinaire.
fn prepare(menu: HMENU, maximized: bool) {
    let set = |command: u32, enabled: bool| {
        let state: MENU_ITEM_FLAGS = if enabled { MF_ENABLED } else { MF_GRAYED };
        // SAFETY: `menu` est valide pendant l'appel, aucun pointeur transmis.
        let _ = unsafe { EnableMenuItem(menu, command, MF_BYCOMMAND | state) };
    };
    set(SC_RESTORE, maximized);
    set(SC_MOVE, !maximized);
    set(SC_SIZE, !maximized);
    set(SC_MAXIMIZE, !maximized);
    // SAFETY: comme ci-dessus.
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
