//! Tous les appels directs à Windows, et le seul `unsafe` de l'application.
//! Le lint exige une justification `SAFETY` sur chaque bloc.
#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

pub mod instance;
pub mod registry;
pub mod signals;

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND},
        Graphics::Dwm::{
            DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWINDOWATTRIBUTE,
            DwmSetWindowAttribute,
        },
        System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize},
        UI::{
            HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi},
            Shell::{SetCurrentProcessExplicitAppUserModelID, ShellExecuteW},
            WindowsAndMessaging::{FindWindowW, SM_CXSMICON, SW_SHOWNORMAL},
        },
    },
    core::{HSTRING, w},
};

/// Ouvre une adresse dans le navigateur. L'appelant l'a déjà validée.
pub fn open_url(url: &str) {
    // SAFETY: les chaînes vivent jusqu'à la fin de l'instruction, les autres pointeurs sont nuls.
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(url),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
}

/// Couleur RVB, dans l'ordre inverse attendu par Windows.
const fn color(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

/// Cadre aux couleurs de l'interface : barre `--side`, liseré et titre `--accent`. Le cadre reste
/// celui de Windows, avec l'ancrage et les raccourcis. Ignoré avant Windows 11.
pub fn paint_frame(window: HWND) {
    let accent = color(0x62, 0xd2, 0xa8);
    let paint = |attribute: DWMWINDOWATTRIBUTE, value: COLORREF| {
        // SAFETY: `value` vit pendant l'appel et la taille annoncée est la sienne. Un `hwnd` périmé
        // rend une erreur.
        let _ = unsafe {
            DwmSetWindowAttribute(
                window,
                attribute,
                (&raw const value).cast(),
                size_of::<COLORREF>() as u32,
            )
        };
    };
    paint(DWMWA_CAPTION_COLOR, color(0x16, 0x17, 0x18));
    paint(DWMWA_BORDER_COLOR, accent);
    paint(DWMWA_TEXT_COLOR, accent);
}

/// Relie la fenêtre au raccourci du menu Démarrer posé par l'installateur.
pub fn set_app_id(id: &str) {
    // SAFETY: la chaîne vit jusqu'à la fin de l'instruction, Windows la copie.
    let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(id)) };
}

/// Côté d'une icône de la zone de notification, à l'échelle de l'écran qui porte la barre.
pub fn tray_icon_size() -> i32 {
    // SAFETY: aucun pointeur transmis, sauf un nom de classe constant. Un `hwnd` périmé donne 0.
    unsafe {
        let dpi = FindWindowW(w!("Shell_TrayWnd"), None)
            .map_or_else(|_| GetDpiForSystem(), |bar| GetDpiForWindow(bar));
        GetSystemMetricsForDpi(SM_CXSMICON, dpi)
    }
}

/// Rend à Windows les pages dont l'application n'a plus besoin, surtout la DLL de WebView2,
/// qui reste chargée après la fermeture. Ce qui sert encore revient tout seul.
pub fn trim_memory() {
    // SAFETY: pseudo-handle du processus courant ; les deux maximums demandent seulement de vider.
    let _ = unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}
