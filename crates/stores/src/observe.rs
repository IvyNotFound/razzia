//! Trials on Epic's account page, with the user at the screen. Only built with the `observe`
//! feature, hence never in the application.
//!
//! [`try_account_click`] makes the account click of the application, alone. The rest is a
//! read-only observation of the account and order pages: it opens one visible window, prints the structure of each new state until the user closes it, and clicks on nothing.
//! No page text, address, identifier, email or cookie is printed: a name of the page is kept only
//! word by word, when the word is in the closed list below.

use crate::{
    epic,
    shop::{Connector, PATIENCE, Shop},
    tab::{Browser, Tab, View},
    webview::Webviews,
};
use razzia_contracts::{
    offer::AccountId,
    store::{SessionStatus, Store, StoreError},
};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::time::sleep;

const PAUSE: Duration = Duration::from_secs(1);

/// Headings already heard of, French and English. The answer only says which one is there.
const HEADINGS: [&str; 8] = [
    "Confirmez votre compte",
    "Confirm Your Account",
    "Bon retour",
    "Bon retour parmi nous",
    "Content de vous revoir",
    "Welcome back",
    "Se connecter",
    "Sign in",
];

const WORDS: &[&str] = &[
    "account",
    "accounts",
    "user",
    "users",
    "profile",
    "card",
    "row",
    "item",
    "list",
    "switch",
    "select",
    "choose",
    "continue",
    "login",
    "signin",
    "sign",
    "in",
    "out",
    "logout",
    "other",
    "another",
    "different",
    "add",
    "remove",
    "new",
    "btn",
    "button",
    "link",
    "text",
    "name",
    "email",
    "avatar",
    "header",
    "title",
    "main",
    "content",
    "container",
    "wrapper",
    "form",
    "root",
    "app",
    "epic",
    "purchase",
    "order",
    "confirm",
    "cancel",
    "close",
    "back",
    "menu",
    "action",
    "primary",
    "secondary",
    "dialog",
    "modal",
    "submit",
    "to",
];

const OBSERVE_JS: &str = r#"
// A word of the list, or its length only.
const name = s => String(s ?? '').split(/([^\p{L}\p{N}]+)/u).map((part, i) =>
    i % 2 ? '-' : part === '' || ARGS.words.includes(part.toLowerCase()) ? part.toLowerCase() : `x${part.length}`).join('');
const tag = e => !e ? null : e.localName.includes('-') ? 'component' : e.localName;
const who = e => !e ? null : ({ tag: tag(e), id: name(e.id), test: name(e.dataset?.testid), role: name(e.getAttribute('role')) });
const CONTROL = 'a, button, input, select, textarea, [role=button], [role=link], [role=option], [role=menuitem], [tabindex]';
const every = [...document.querySelectorAll('*')];
const controls = every.filter(e => e.matches(CONTROL));
return {
    top: window.top === window,
    headings: every.filter(e => e.matches('h1, h2, h3, [role=heading]') && shown(e, 4)).map(e => ({ tag: tag(e), known: ARGS.headings.indexOf(text(e)), length: text(e).length })),
    controls: controls.slice(0, 60).map(e => ({
        ...who(e), parent: who(e.parentElement), type: name(e.getAttribute('type')), classes: name(e.getAttribute('class')).slice(0, 120),
        shown: shown(e, 4), disabled: !!e.disabled || e.getAttribute('aria-disabled') === 'true',
        length: text(e).length, address: /\S@\S/.test(text(e)), images: e.querySelectorAll('img, svg').length,
        inside: e.querySelectorAll(CONTROL).length, alike: [...(e.parentElement?.children ?? [])].filter(o => o.localName === e.localName).length,
    })),
    more: Math.max(0, controls.length - 60),
    components: every.filter(e => e.shadowRoot).length,
    frames: every.filter(e => e.localName === 'iframe').length,
};"#;

/// Structure of the page on screen. `None` while it has nothing usable to say.
pub(crate) async fn structure(tab: &Tab) -> Option<Value> {
    let args = json!({ "words": WORDS, "headings": HEADINGS });
    for host in tab.hosts() {
        if let Ok(Some(seen)) = tab.glance_at::<Value>(host, &args, OBSERVE_JS).await {
            return Some(seen);
        }
    }
    None
}

/// Opens the login page, or the order of `claim_ref`, and prints each new state until the user
/// closes the window.
pub async fn observe_epic(
    app: &tauri::AppHandle,
    profiles: PathBuf,
    claim_ref: Option<&str>,
) -> Result<(), StoreError> {
    let epic = epic::Epic::new();
    let url = epic.observed(claim_ref)?;
    let browser = Webviews::new(app.clone(), profiles);
    let account = AccountId::default();
    let page = browser
        .open(epic.site, &account, url, View::Visible)
        .await?;
    let tab = Tab::new(page, epic.site, Duration::from_secs(5)).quiet();
    let watch = async {
        let mut last = String::new();
        loop {
            let place = tab.describe().await;
            let shape = structure(&tab).await.unwrap_or_default();
            let state = format!("{place}\n{shape:#}");
            if state != last {
                println!("{state}\n");
                last = state;
            }
            sleep(PAUSE).await;
        }
    };
    tokio::select! {
        biased;
        () = tab.closed() => {}
        () = watch => {}
    }
    tab.close().await;
    Ok(())
}

/// Session of the profile. Never clicks.
pub async fn epic_session(
    app: &tauri::AppHandle,
    profiles: PathBuf,
) -> Result<SessionStatus, StoreError> {
    let browser = Arc::new(Webviews::new(app.clone(), profiles));
    let epic = epic::Epic {
        accounts: None,
        ..epic::Epic::new()
    };
    let shop = Shop::new(browser, epic);
    shop.session(&AccountId::default()).await
}

/// What an account click gave.
#[derive(Debug)]
pub struct AccountClick {
    pub before: Result<SessionStatus, StoreError>,
    pub clicked: bool,
    /// The window came back to the store.
    pub back: Result<bool, StoreError>,
    pub after: Result<SessionStatus, StoreError>,
}

impl AccountClick {
    pub fn worked(&self) -> bool {
        self.clicked && self.back == Ok(true) && self.after == Ok(SessionStatus::Connected)
    }
}

/// Lets razzia confirm the only account with ONE REAL CLICK, in a hidden window and with the code
/// of the application, whatever the state of the session. With a session still open, it proves the
/// recognition and the click, not that an expired session is reopened.
pub async fn try_account_click(app: &tauri::AppHandle, profiles: PathBuf) -> AccountClick {
    let before = epic_session(app, profiles.clone()).await;
    let epic = epic::Epic::new();
    let back = async {
        let account = AccountId::default();
        let browser = Webviews::new(app.clone(), profiles.clone());
        let page = browser.open(epic.site, &account, epic.home_url(), View::Hidden);
        let tab = Tab::new(page.await?, epic.site, PATIENCE);
        let back = epic.renew(&tab).await;
        tab.close().await;
        back
    }
    .await;
    let clicked = epic.has_chosen();
    let after = epic_session(app, profiles).await;
    AccountClick {
        before,
        clicked,
        back,
        after,
    }
}
