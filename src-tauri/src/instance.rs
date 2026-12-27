//! Instance unique : la seconde exécution demande à la première d'ouvrir sa fenêtre.
#![allow(unsafe_code)]

use crate::{autostart, signals};
use std::time::Duration;
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, LPARAM, WPARAM},
        System::Threading::CreateMutexW,
        UI::WindowsAndMessaging::{
            AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, PostMessageW,
        },
    },
    core::w,
};

/// `false` : une autre instance tourne déjà, il faut quitter.
pub fn acquire() -> bool {
    // Windows ferme le mutex à la fin du processus, même après un crash.
    let created = unsafe { CreateMutexW(None, false, w!("Local\\io.github.ivynotfound.razzia")) };
    if created.is_ok() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
        return true;
    }
    if !std::env::args().any(|a| a == autostart::ARG) {
        ask_first_instance_to_open();
    }
    false
}

fn ask_first_instance_to_open() {
    // La première instance peut être encore en train de démarrer.
    for _ in 0..60 {
        if let Ok(hwnd) = unsafe { FindWindowW(signals::CLASS, None) } {
            unsafe {
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                // Sans ce droit, sa fenêtre resterait derrière les autres.
                let _ = AllowSetForegroundWindow(pid);
                let _ = PostMessageW(Some(hwnd), signals::OPEN, WPARAM(0), LPARAM(0));
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}
