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
        Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME},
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
    core::{HSTRING, PWSTR, Result, w},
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
/// celui de Windows, avec l'ancrage et les raccourcis. Refusé avant Windows 11.
pub fn paint_frame(window: HWND) -> Result<()> {
    let accent = color(0x62, 0xd2, 0xa8);
    let paint = |attribute: DWMWINDOWATTRIBUTE, value: COLORREF| {
        // SAFETY: ces trois attributs attendent un `COLORREF`. `value` vit pendant l'appel, Windows
        // la copie, et la taille annoncée est la sienne. Un `hwnd` périmé rend une erreur.
        unsafe {
            DwmSetWindowAttribute(
                window,
                attribute,
                (&raw const value).cast(),
                size_of::<COLORREF>() as u32,
            )
        }
    };
    paint(DWMWA_CAPTION_COLOR, color(0x16, 0x17, 0x18))?;
    paint(DWMWA_BORDER_COLOR, accent)?;
    paint(DWMWA_TEXT_COLOR, accent)
}

/// Langues d'affichage de Windows, préférée d'abord, en étiquettes BCP 47.
pub fn ui_languages() -> Vec<String> {
    let (mut count, mut length) = (0, 0);
    // SAFETY: sans tampon, Windows écrit seulement la taille voulue dans `length`, qui vit
    // pendant l'appel comme `count`.
    let sized =
        unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut length) };
    if sized.is_err() {
        return Vec::new();
    }
    let mut names = vec![0u16; length as usize];
    // SAFETY: `names` a `length` éléments, la taille annoncée, et vit pendant l'appel.
    let read = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            Some(PWSTR(names.as_mut_ptr())),
            &mut length,
        )
    };
    if read.is_err() {
        return Vec::new();
    }
    // Chaque nom finit par un zéro, la liste par un second.
    let names = names.split(|c| *c == 0).filter(|name| !name.is_empty());
    names.map(String::from_utf16_lossy).collect()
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
