//! Every direct call to Windows, and the only `unsafe` of the application.
//! The lint requires a `SAFETY` note on each block.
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

/// Hands an address to the program in charge of it. The caller already validated it. False if
/// Windows refuses, without showing anything.
pub fn open_url(url: &str) -> bool {
    let url = HSTRING::from(url);
    let mut request = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // No deferred wait: the calling thread has no message loop.
        fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
        lpVerb: w!("open"),
        lpFile: PCWSTR(url.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `url` and `request` live during the call, the announced size is right, the other
    // pointers are null.
    unsafe { ShellExecuteExW(&mut request) }.is_ok()
}

/// "10.0.26300". `GetVersionEx` lies to programs that do not declare themselves compatible.
pub fn version() -> String {
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` lives during the call and announces its own size. The call never fails.
    let _ = unsafe { RtlGetVersion(&mut info) };
    let OSVERSIONINFOW {
        dwMajorVersion: major,
        dwMinorVersion: minor,
        dwBuildNumber: build,
        ..
    } = info;
    format!("{major}.{minor}.{build}")
}

/// RGB colour, in the reverse order that Windows expects.
const fn color(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

/// Display languages of Windows, preferred first, as BCP 47 tags.
pub fn ui_languages() -> Vec<String> {
    let (mut count, mut length) = (0, 0);
    // SAFETY: without a buffer, Windows only writes the required size into `length`, which lives
    // during the call, as does `count`.
    let sized =
        unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut length) };
    if sized.is_err() {
        return Vec::new();
    }
    let mut names = vec![0u16; length as usize];
    // SAFETY: `names` has `length` elements, the announced size, and lives during the call.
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
    // Each name ends with a zero, the list with a second one.
    let names = names.split(|c| *c == 0).filter(|name| !name.is_empty());
    names.map(String::from_utf16_lossy).collect()
}

/// Links the window to the Start menu shortcut left by the installer.
pub fn set_app_id(id: &str) {
    // SAFETY: the string lives until the end of the statement, Windows copies it.
    let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(id)) };
}

/// Side of a notification area icon, at the scale of the screen that holds the taskbar.
pub fn tray_icon_size() -> i32 {
    // SAFETY: no pointer is passed, except a constant class name. A stale `hwnd` gives 0.
    unsafe {
        let dpi = FindWindowW(w!("Shell_TrayWnd"), None)
            .map_or_else(|_| GetDpiForSystem(), |bar| GetDpiForWindow(bar));
        GetSystemMetricsForDpi(SM_CXSMICON, dpi)
    }
}

/// Gives back to Windows the pages the application no longer needs, mostly the WebView2 DLL, which
/// stays loaded after closing. Whatever is still used comes back by itself.
pub fn trim_memory() {
    // SAFETY: pseudo-handle of the current process; both maximums only ask to empty it.
    let _ = unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}
