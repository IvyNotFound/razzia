//! Single instance: the second run asks the first one to open its window.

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

/// `false`: another instance is already running, this one must quit.
pub fn acquire() -> bool {
    // Windows closes the mutex when the process ends, even after a crash.
    let name = HSTRING::from(format!("Local\\{}", paths::instance_name()));
    // SAFETY: `name` lives during the call, no security attribute is passed.
    let created = unsafe { CreateMutexW(None, false, &name) };
    // SAFETY: reads a value of the current thread, right after the call that sets it.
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
    // The first instance may still be starting.
    for _ in 0..60 {
        // SAFETY: `class` lives during the call; Windows keeps no pointer.
        if let Ok(hwnd) = unsafe { FindWindowW(&class, None) } {
            // SAFETY: `pid` lives during the call; a stale `hwnd` gives an error, not an invalid access.
            // The message carries no pointer.
            unsafe {
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                // Without this right, its window would stay behind the others.
                let _ = AllowSetForegroundWindow(pid);
                let _ = PostMessageW(Some(hwnd), signals::OPEN, WPARAM(0), LPARAM(0));
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}
