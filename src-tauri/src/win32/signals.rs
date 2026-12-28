//! What Windows tells us, without ever asking: appearance, sleep, network, second instance.
//! The end of the session goes through `RunEvent::Exit`, which Tauri emits on `WM_ENDSESSION`.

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

/// Class of the hidden window, which a second instance uses to find the first one.
pub fn class_name() -> HSTRING {
    format!("{}.signals", paths::instance_name()).into()
}

/// Sent by a second instance.
pub const OPEN: u32 = WM_APP + 1;

/// To be called on the main thread: Tauri's loop dispatches the window's messages.
pub fn start() -> Result<()> {
    let class = class_name();
    // SAFETY: `class` lives during both calls, the three callbacks have the expected signature and
    // use no context, and `resume` is never freed. The other pointers are local and only used during
    // the call.
    unsafe {
        let module = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: module.into(),
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        });
        // Never shown. A message-only window would not receive broadcasts.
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

        // Subscriptions kept until the end of the process: Windows frees them.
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
        // SAFETY: parameters received from Windows, passed on unchanged.
        _ => return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
    LRESULT(0)
}

unsafe extern "system" fn on_power(_: *const c_void, kind: u32, _: *const c_void) -> u32 {
    // Sent once at each wake-up, whether the user is there or not.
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
    /// Local network or captive portal. Also wrongly announced when a DNS filter blocks Windows'
    /// access test: without proof of the contrary, the network gets its chance.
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
            // DNS filter: Windows never announces "Internet", the application works anyway.
            (Option::None, Partial, Some(NetworkUp)),
            (Some(None), Partial, Some(NetworkUp)),
            (Some(Internet), Partial, Some(NetworkDown)),
            // The router restarted, then access comes back: new signal.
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

    /// The only test that takes the global queue. The real network subscription of Windows takes part.
    #[test]
    fn windows_callbacks_reach_the_queue() {
        let mut events = events::channel();
        start().unwrap();
        let network = std::iter::repeat_with(|| events.blocking_recv())
            .find(|e| matches!(e, Some(Event::Network(_))));
        assert!(network.is_some());
        // SAFETY: `on_power` ignores its pointers.
        unsafe { on_power(std::ptr::null(), PBT_APMRESUMEAUTOMATIC, std::ptr::null()) };
        let event = events.blocking_recv();
        assert!(matches!(event, Some(Event::Resumed)), "{event:?}");
    }
}
