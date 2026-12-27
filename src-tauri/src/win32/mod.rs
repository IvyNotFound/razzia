//! Tous les appels directs à Windows, et le seul `unsafe` de l'application.
#![allow(unsafe_code)]

pub mod instance;
pub mod registry;
pub mod signals;

use windows::{
    Win32::{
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

/// Relie la fenêtre au raccourci du menu Démarrer posé par l'installateur.
pub fn set_app_id(id: &str) {
    let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(id)) };
}

/// Côté d'une icône de la zone de notification, à l'échelle de l'écran qui porte la barre.
pub fn tray_icon_size() -> i32 {
    unsafe {
        let dpi = FindWindowW(w!("Shell_TrayWnd"), None)
            .map_or_else(|_| GetDpiForSystem(), |bar| GetDpiForWindow(bar));
        GetSystemMetricsForDpi(SM_CXSMICON, dpi)
    }
}

/// Rend à Windows les pages dont l'application n'a plus besoin, surtout la DLL de WebView2,
/// qui reste chargée après la fermeture. Ce qui sert encore revient tout seul.
pub fn trim_memory() {
    let _ = unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}
