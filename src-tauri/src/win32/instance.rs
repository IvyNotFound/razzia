//! Instance unique : la seconde exécution demande à la première d'ouvrir sa fenêtre.

use super::signals;
use crate::autostart;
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
    // SAFETY: nom constant terminé par un zéro, aucun attribut de sécurité transmis.
    let created = unsafe { CreateMutexW(None, false, w!("Local\\io.github.ivynotfound.razzia")) };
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
    // La première instance peut être encore en train de démarrer.
    for _ in 0..60 {
        // SAFETY: classe constante terminée par un zéro ; Windows ne garde aucun pointeur.
        if let Ok(hwnd) = unsafe { FindWindowW(signals::CLASS, None) } {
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
