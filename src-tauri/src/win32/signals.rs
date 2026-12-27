//! Ce que Windows nous dit, sans jamais l'interroger : apparence, veille, réseau, seconde instance.
//! La fin de session passe par `RunEvent::Exit`, que Tauri émet sur `WM_ENDSESSION`.

use crate::{
    events::{self, Event},
    paths,
};
use razzia_contracts::api::SystemSignal;
use std::ffi::c_void;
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
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DEVICE_NOTIFY_CALLBACK, DefWindowProcW, PBT_APMRESUMEAUTOMATIC,
            RegisterClassW, WINDOW_STYLE, WM_APP, WM_DISPLAYCHANGE, WM_SETTINGCHANGE, WNDCLASSW,
            WS_EX_TOOLWINDOW,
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
        CreateWindowExW(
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
    }
}
