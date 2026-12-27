//! Instance unique : la seconde exécution demande à la première d'ouvrir sa fenêtre.

use super::signals;
use crate::{autostart, paths};
use std::time::Duration;
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, LPARAM, WPARAM},
        System::Threading::CreateMutexW,
        UI::WindowsAndMessaging::{
            AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, PostMessageW,
        },
    },
    core::HSTRING,
};

/// `false` : une autre instance tourne déjà, il faut quitter.
pub fn acquire() -> bool {
    // Windows ferme le mutex à la fin du processus, même après un crash.
    let name = HSTRING::from(format!("Local\\{}", paths::instance_name()));
    // SAFETY: `name` vit pendant l'appel, aucun attribut de sécurité transmis.
    let created = unsafe { CreateMutexW(None, false, &name) };
    // SAFETY: lit une valeur propre au fil courant, juste après l'appel qui la fixe.
    if created.is_ok() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
        return true;
    }
    if !std::env::args().any(|a| a == autostart::ARG) {
        ask_first_instance_to_open();
    }
    false
}

fn ask_first_instance_to_open() {
    let class = signals::class_name();
    // La première instance peut être encore en train de démarrer.
    for _ in 0..60 {
        // SAFETY: `class` vit pendant l'appel ; Windows ne garde aucun pointeur.
        if let Ok(hwnd) = unsafe { FindWindowW(&class, None) } {
            // SAFETY: `pid` vit pendant l'appel ; un `hwnd` périmé donne une erreur, pas un accès invalide.
            // Le message ne transporte aucun pointeur.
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
