//! Ce que Windows nous dit, sans jamais l'interroger : apparence, veille, verrouillage, réseau,
//! seconde instance.
//! La fin de session passe par `RunEvent::Exit`, que Tauri émet sur `WM_ENDSESSION`.

use crate::{
    events::{self, Event},
    paths,
};
use razzia_contracts::api::SystemSignal;
use std::{
    ffi::c_void,
    sync::atomic::{AtomicIsize, Ordering},
};
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM},
        NetworkManagement::IpHelper::NotifyNetworkConnectivityHintChange,
        Networking::WinSock::{
            NL_NETWORK_CONNECTIVITY_HINT, NetworkConnectivityLevelHintInternetAccess,
            NetworkConnectivityLevelHintNone,
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            Power::{DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, PowerRegisterSuspendResumeNotification},
            RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification},
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DEVICE_NOTIFY_CALLBACK, DefWindowProcW, PBT_APMRESUMEAUTOMATIC,
            RegisterClassW, WINDOW_STYLE, WM_APP, WM_DISPLAYCHANGE, WM_SETTINGCHANGE,
            WM_WTSSESSION_CHANGE, WNDCLASSW, WS_EX_TOOLWINDOW, WTS_SESSION_LOCK,
        },
    },
    core::{HSTRING, PCWSTR, Result},
};

/// Classe de la fenêtre cachée, par laquelle une seconde instance trouve la première.
pub fn class_name() -> HSTRING {
    format!("{}.signaux", paths::instance_name()).into()
}

/// Envoyé par une seconde instance.
pub const OPEN: u32 = WM_APP + 1;

/// La fenêtre cachée, une fois créée. Elle vit jusqu'à la fin du processus.
static WINDOW: AtomicIsize = AtomicIsize::new(0);

pub fn window() -> Option<HWND> {
    match WINDOW.load(Ordering::Relaxed) {
        0 => None,
        hwnd => Some(HWND(hwnd as *mut c_void)),
    }
}

/// À appeler sur le fil principal : la boucle de Tauri distribue les messages de la fenêtre.
pub fn start() -> Result<()> {
    let class = class_name();
    // SAFETY: `class` vit pendant les deux appels, les trois fonctions rappelées ont la signature attendue et
    // n'utilisent aucun contexte, et `resume` n'est jamais libéré. Les autres pointeurs sont locaux
    // et ne servent que pendant l'appel.
    unsafe {
        let module = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: module.into(),
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        });
        // Jamais affichée. Une fenêtre « message seulement » ne recevrait pas les diffusions.
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            &class,
            &class,
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module.into()),
            None,
        )?;
        WINDOW.store(window.0 as isize, Ordering::Relaxed);
        // Sans lui, une clé en attente s'efface quand même au bout de quelques minutes.
        if let Err(error) = WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION) {
            tracing::warn!(%error, "verrouillage de session non suivi");
        }

        // Abonnements gardés jusqu'à la fin du processus : Windows les libère.
        let resume = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(on_power),
            Context: std::ptr::null_mut(),
        }));
        let mut subscription = std::ptr::null_mut();
        PowerRegisterSuspendResumeNotification(
            DEVICE_NOTIFY_CALLBACK,
            HANDLE((&raw mut *resume).cast()),
            &mut subscription,
        )
        .ok()?;
        let mut subscription = HANDLE::default();
        NotifyNetworkConnectivityHintChange(Some(on_network), None, true, &mut subscription).ok()
    }
}

unsafe extern "system" fn on_message(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        OPEN => events::open(None),
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE => events::send(Event::Appearance),
        WM_WTSSESSION_CHANGE if wparam.0 == WTS_SESSION_LOCK as usize => {
            events::send(Event::Locked);
        }
        // SAFETY: paramètres reçus de Windows, rendus tels quels.
        _ => return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
    LRESULT(0)
}

unsafe extern "system" fn on_power(_: *const c_void, kind: u32, _: *const c_void) -> u32 {
    // Émis une fois à chaque réveil, que l'utilisateur soit là ou non.
    if kind == PBT_APMRESUMEAUTOMATIC {
        events::send(Event::Resumed);
    }
    0
}

unsafe extern "system" fn on_network(_: *const c_void, hint: NL_NETWORK_CONNECTIVITY_HINT) {
    events::send(Event::Network(match hint.ConnectivityLevel {
        l if l == NetworkConnectivityLevelHintNone => Level::None,
        l if l == NetworkConnectivityLevelHintInternetAccess => Level::Internet,
        _ => Level::Partial,
    }));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    None,
    /// Réseau local ou portail captif. Aussi annoncé à tort quand un filtre DNS bloque le
    /// test d'accès de Windows : sans preuve du contraire, on laisse sa chance au réseau.
    Partial,
    Internet,
}

pub fn network_signal(previous: Option<Level>, level: Level) -> Option<SystemSignal> {
    use Level::*;
    if previous == Some(level) {
        return Option::None;
    }
    match (previous, level) {
        (_, None) | (Some(Internet), Partial) => Some(SystemSignal::NetworkDown),
        (_, Internet) | (Option::None | Some(None), Partial) => Some(SystemSignal::NetworkUp),
        _ => Option::None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Level::*, *};
    use SystemSignal::{NetworkDown, NetworkUp};
    use windows::Win32::UI::WindowsAndMessaging::WTS_SESSION_UNLOCK;

    #[test]
    fn network_transitions() {
        for (previous, level, expected) in [
            (Option::None, Internet, Some(NetworkUp)),
            (Option::None, None, Some(NetworkDown)),
            // Filtre DNS : Windows n'annonce jamais « Internet », l'application marche quand même.
            (Option::None, Partial, Some(NetworkUp)),
            (Some(None), Partial, Some(NetworkUp)),
            (Some(Internet), Partial, Some(NetworkDown)),
            // La box a redémarré, puis l'accès revient : nouveau signal.
            (Some(Partial), Internet, Some(NetworkUp)),
            (Some(Partial), None, Some(NetworkDown)),
            (Some(None), Internet, Some(NetworkUp)),
            (Some(Internet), Internet, Option::None),
            (Some(Partial), Partial, Option::None),
            (Some(None), None, Option::None),
        ] {
            assert_eq!(
                network_signal(previous, level),
                expected,
                "{previous:?} → {level:?}"
            );
        }
    }

    /// Seul test qui prend la file globale. Le vrai abonnement réseau de Windows y participe.
    #[test]
    fn windows_callbacks_reach_the_queue() {
        let mut events = events::channel();
        start().unwrap();
        let network = std::iter::repeat_with(|| events.blocking_recv())
            .find(|e| matches!(e, Some(Event::Network(_))));
        assert!(network.is_some());
        // SAFETY: `on_power` ignore ses pointeurs.
        unsafe { on_power(std::ptr::null(), PBT_APMRESUMEAUTOMATIC, std::ptr::null()) };
        let event = events.blocking_recv();
        assert!(matches!(event, Some(Event::Resumed)), "{event:?}");
        let session = |change: u32| {
            let window = window().unwrap();
            // SAFETY: fenêtre créée par ce fil ; ce message ne transporte aucun pointeur.
            unsafe {
                on_message(
                    window,
                    WM_WTSSESSION_CHANGE,
                    WPARAM(change as usize),
                    LPARAM(1),
                )
            };
        };
        // Un déverrouillage ne dit rien : le verrouillage est le premier événement reçu.
        session(WTS_SESSION_UNLOCK);
        session(WTS_SESSION_LOCK);
        let next = std::iter::repeat_with(|| events.blocking_recv())
            .find(|e| !matches!(e, Some(Event::Network(_) | Event::Appearance)));
        assert!(matches!(next, Some(Some(Event::Locked))), "{next:?}");
    }
}
