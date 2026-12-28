//! Tous les appels directs à Windows, et le seul `unsafe` de l'application.
//! Le lint exige une justification `SAFETY` sur chaque bloc.
#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

pub mod frame;
pub mod instance;
pub mod registry;
pub mod signals;

use windows::{
    Wdk::System::SystemServices::RtlGetVersion,
    Win32::{
        Foundation::COLORREF,
        Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME},
        System::SystemInformation::OSVERSIONINFOW,
        System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize},
        UI::{
            HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi},
            Shell::{
                SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
                SetCurrentProcessExplicitAppUserModelID, ShellExecuteExW,
            },
            WindowsAndMessaging::{FindWindowW, SM_CXSMICON, SW_SHOWNORMAL},
        },
    },
    core::{HSTRING, PCWSTR, PWSTR, w},
};

/// Confie une adresse au programme qui s'en charge. L'appelant l'a déjà validée. Faux si Windows
/// refuse, sans rien afficher.
pub fn open_url(url: &str) -> bool {
    let url = HSTRING::from(url);
    let mut request = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // Sans attente différée : le fil appelant n'a pas de boucle de messages.
        fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
        lpVerb: w!("open"),
        lpFile: PCWSTR(url.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `url` et `request` vivent pendant l'appel, la taille annoncée est la bonne, les autres
    // pointeurs sont nuls.
    unsafe { ShellExecuteExW(&mut request) }.is_ok()
}

/// « 10.0.26300 ». `GetVersionEx` ment aux programmes qui ne se déclarent pas compatibles.
pub fn version() -> String {
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` vit pendant l'appel et annonce sa propre taille. L'appel n'échoue jamais.
    let _ = unsafe { RtlGetVersion(&mut info) };
    let OSVERSIONINFOW {
        dwMajorVersion: major,
        dwMinorVersion: minor,
        dwBuildNumber: build,
        ..
    } = info;
    format!("{major}.{minor}.{build}")
}

/// Couleur RVB, dans l'ordre inverse attendu par Windows.
const fn color(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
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
