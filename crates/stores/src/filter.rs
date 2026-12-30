//! Request filter of a window, iframes and workers included.
//!
//! Cancelling a navigation is not enough: WebView2 may already have sent the request, cookies
//! included. This is the only place in the crate that calls WebView2 directly, hence the only
//! `unsafe` module.
//!
//! Known limits, which this WebView2 event does not show:
//! - WebSockets;
//! - preloads requested by a page through `<script type="speculationrules">`;
//! - the target of a redirect decided by a server: only the first address comes through here.
//!
//! None of them can act in the connector's place: they let a request leave the page, without ever
//! showing the cart or the payment.

#![allow(unsafe_code)]

use tauri::webview::PlatformWebview;
use webview2_com::{
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        ICoreWebView2_22, ICoreWebView2Settings4, ICoreWebView2WebResourceRequest,
        ICoreWebView2WebResourceResponse,
    },
    WebResourceRequestedEventHandler, take_pwstr,
};
use windows::{
    Win32::Foundation::E_POINTER,
    core::{Interface, PWSTR, Result, w},
};

fn address(request: &ICoreWebView2WebResourceRequest) -> Result<String> {
    let mut raw = PWSTR::null();
    // SAFETY: `raw` is a valid location for the duration of the call. On success, WebView2 stores a
    // COM-allocated string in it, which `take_pwstr` frees exactly once.
    unsafe {
        request.Uri(&mut raw)?;
        Ok(take_pwstr(raw))
    }
}

fn settings(webview: &PlatformWebview) -> Result<ICoreWebView2Settings4> {
    // SAFETY: `with_webview` hands over a live controller, on the thread that created it.
    unsafe { webview.controller().CoreWebView2()?.Settings()?.cast() }
}

/// Forbids WebView2 to save passwords. It is already its default: written down so that it never
/// depends on it.
///
/// Call it on the window's thread, before any navigation.
pub(crate) fn never_save_passwords(webview: &PlatformWebview) -> Result<()> {
    // SAFETY: live settings, on their own thread.
    unsafe { settings(webview)?.SetIsPasswordAutosaveEnabled(false) }
}

/// True if WebView2 may save the passwords typed in this window.
#[cfg(test)]
pub(crate) fn saves_passwords(webview: &PlatformWebview) -> Result<bool> {
    let mut on = Default::default();
    // SAFETY: live settings, on their own thread; `on` is a valid location.
    unsafe { settings(webview)?.IsPasswordAutosaveEnabled(&mut on)? };
    Ok(on.as_bool())
}

/// Builds the 403 answer given in place of the server's.
pub(crate) fn refusal(
    webview: &PlatformWebview,
) -> impl Fn() -> Result<ICoreWebView2WebResourceResponse> + 'static {
    let environment = webview.environment();
    move || {
        // SAFETY: the environment is held by this closure, which is called on the window's thread.
        // The texts are zero-terminated constants.
        unsafe { environment.CreateWebResourceResponse(None, 403, w!("Blocked"), w!("")) }
    }
}

/// Answers with `refusal` every request that `allows` rejects, or whose address cannot be read. If
/// that answer is impossible, stops the page and calls `close`. The handler belongs to the webview
/// and is released with it.
///
/// Call it on the window's thread, before any navigation.
pub(crate) fn install(
    webview: &PlatformWebview,
    allows: impl Fn(&str) -> bool + 'static,
    refusal: impl Fn() -> Result<ICoreWebView2WebResourceResponse> + 'static,
    close: impl Fn() + 'static,
) -> Result<()> {
    // SAFETY: `with_webview` hands over a live controller, on the thread that created it.
    let core: ICoreWebView2_22 = unsafe { webview.controller().CoreWebView2()? }.cast()?;
    let handler = WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
        let refused = args.ok_or_else(|| E_POINTER.into()).and_then(|args| {
            // SAFETY: `args` is valid for the whole handler call, on this same thread.
            let request = unsafe { args.Request() };
            if request
                .and_then(|r| address(&r))
                .is_ok_and(|url| allows(&url))
            {
                return Ok(());
            }
            let response = refusal()?;
            // SAFETY: same conditions, with a live answer.
            unsafe { args.SetResponse(&response) }
        });
        if refused.is_err() {
            if let Some(core) = sender {
                // SAFETY: the sender is this event's webview, alive, on its own thread.
                let _ = unsafe { core.Stop() };
            }
            close();
        }
        refused
    }));
    let mut token = Default::default();
    // SAFETY: live COM objects, on their own thread; `token` is a valid location. WebView2 keeps
    // its own reference to the handler.
    unsafe {
        core.add_WebResourceRequested(&handler, &mut token)?;
        core.AddWebResourceRequestedFilterWithRequestSourceKinds(
            w!("*"),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        )
    }
}
