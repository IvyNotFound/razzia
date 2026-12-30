//! Sessions, claims and proof of ownership, one module per store.
//!
//! - [`shop`]: the `Store` trait, common to all stores. The only place that opens and closes a
//!   page.
//! - [`tab`]: reading a page, common states (network, captcha, session) and the final click.
//! - [`webview`]: the real WebView2 window.
//! - [`filter`]: blocks requests to the cart and the payment.
//! - one module per store: its addresses, its selectors and how to interpret them.

mod epic;
mod filter;
mod gog;
#[cfg(any(feature = "observe", test))]
mod observe;
mod shop;
mod steam;
mod tab;
mod webview;

#[cfg(test)]
mod tests;

#[cfg(any(feature = "observe", test))]
pub use observe::{AccountClick, epic_session, observe_epic, try_account_click};

use razzia_contracts::store::Store;
use std::{path::PathBuf, sync::Arc};

/// Stores, ready to use. `profiles` receives one folder per store and per account.
///
/// The shell must not grant any capability to the `store-*` windows, nor exit when the last window
/// closes.
pub fn all(app: &tauri::AppHandle, profiles: PathBuf) -> Vec<Arc<dyn Store>> {
    let browser: Arc<dyn tab::Browser> = Arc::new(webview::Webviews::new(app.clone(), profiles));
    vec![
        Arc::new(shop::Shop::new(browser.clone(), epic::Epic::new())),
        Arc::new(shop::Shop::new(browser.clone(), gog::Gog)),
        Arc::new(shop::Shop::new(browser, steam::Steam::new())),
    ]
}
