//! Trials on Epic's account page, with the user at the screen. Only built with the `observe`
//! feature, hence never in the application.
//!
//! [`confirm_epic_account`] makes the one click the application does not make yet. The rest is a
//! read-only observation of the account and order pages: it opens one visible window, prints the structure of each new state until the user closes it, and clicks on nothing.
//! No page text, address, identifier, email or cookie is printed: a name of the page is kept only
//! word by word, when the word is in the closed list below.

use crate::{
    epic,
    shop::Shop,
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

/// What the first real account click gave.
#[derive(Debug, PartialEq, Eq)]
pub enum Confirmed {
    /// The session is not known to be closed: nothing was tried.
    NotNeeded,
    /// Session read without the click, before and after, and what the attempt itself returned.
    Tried {
        attempt: Result<SessionStatus, StoreError>,
        after: Result<SessionStatus, StoreError>,
    },
}

/// Session of the profile, read like the application does. Never clicks.
pub async fn epic_session(
    app: &tauri::AppHandle,
    profiles: PathBuf,
) -> Result<SessionStatus, StoreError> {
    let browser = Arc::new(Webviews::new(app.clone(), profiles));
    let shop = Shop::new(browser, epic::Epic::new());
    shop.session(&AccountId::default()).await
}

/// If the session is closed, lets razzia confirm the only account with one click, in a hidden
/// window as the application would, then reads the session again without the click.
pub async fn confirm_epic_account(app: &tauri::AppHandle, profiles: PathBuf) -> Confirmed {
    if epic_session(app, profiles.clone()).await != Ok(SessionStatus::Disconnected) {
        return Confirmed::NotNeeded;
    }
    let epic = epic::Epic {
        accounts: Some(&epic::OBSERVED),
        ..epic::Epic::new()
    };
    let browser = Arc::new(Webviews::new(app.clone(), profiles.clone()));
    let attempt = Shop::new(browser, epic)
        .session(&AccountId::default())
        .await;
    let after = epic_session(app, profiles).await;
    Confirmed::Tried { attempt, after }
}
