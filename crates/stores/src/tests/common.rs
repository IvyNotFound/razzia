//! Common rules: domains, profiles, login, calls abandoned halfway.

use super::*;
use crate::{
    epic::Epic,
    gog::{self, Gog},
    tab::Language,
    webview::{Look, is_google_refusal, profile_dir},
};
use std::{path::Path, time::Duration};

fn url(s: &str) -> Url {
    Url::parse(s).unwrap()
}

#[test]
fn navigation_stays_on_the_listed_domains() {
    for ok in [
        "https://www.gog.com/en/",
        "https://login.gog.com/auth",
        "https://gog.com/",
        "https://accounts.google.com/v3/signin",
    ] {
        assert!(gog::SITE.allows(&url(ok)), "{ok}");
    }
    for ko in [
        "http://www.gog.com/en/",
        "https://evilgog.com/",
        "https://www.gog.com.evil.test/",
        "https://www.gog.com:8443/",
        "https://a@www.gog.com/",
        "http://tauri.localhost/",
        "https://tauri.localhost/",
        "file:///C:/",
        "data:text/html,x",
        // Cart and payment.
        "https://www.gog.com/en/checkout/manual/x",
        "https://www.gog.com/cart",
        "https://www.gog.com/en/Cart/x",
        "https://cart.gog.com/",
        "https://payment.gog.com/x",
        "https://www.gog.com/%63heckout",
    ] {
        assert!(!gog::SITE.allows(&url(ko)), "{ko}");
    }
}

#[test]
fn a_profile_never_leaves_its_folder() {
    let root = Path::new("racine");
    let dir = |name: &str| profile_dir(root, &gog::SITE, &AccountId(name.into()));
    assert_eq!(dir("default"), Ok(root.join("gog").join("default")));
    for ko in ["", ".", "..", "../x", "a/b", "a\\b", "C:", "é", " "] {
        assert!(dir(ko).is_err(), "{ko}");
    }
}

#[test]
fn google_refusal_is_recognised() {
    assert!(is_google_refusal(&url(
        "https://accounts.google.com/v3/signin/rejected?x=1"
    )));
    assert!(is_google_refusal(&url(
        "https://accounts.google.com/signin/oauth/error?authError=disallowed_useragent"
    )));
    assert!(!is_google_refusal(&url(
        "https://accounts.google.com/v3/signin/identifier"
    )));
    assert!(!is_google_refusal(&url("https://www.gog.com/rejected")));
}

fn bench() -> Bench<Gog> {
    let b = Bench::new(Gog);
    b.value(gog::SESSION_JS, json!({ "status": 200, "logged": false }));
    b
}

#[tokio::test(start_paused = true)]
async fn login_waits_for_the_user_and_ignores_a_captcha() {
    let b = bench();
    b.set(
        gog::SESSION_JS,
        [
            page("login.gog.com", json!({ "captcha": true })),
            page("login.gog.com", json!({ "code": true })),
            Reply::Value(json!({ "status": 200, "logged": false })),
            Reply::Value(json!({ "status": 200, "logged": true })),
        ],
    );
    let out = b.shop.login(&AccountId::default()).await;
    assert_eq!(out, Ok(SessionStatus::Connected));
    b.assert_closed();
}

#[tokio::test(start_paused = true)]
async fn login_ends_when_the_window_is_closed_refused_or_too_long() {
    let b = bench();
    b.world.lock().unwrap().user_closes = true;
    let out = b.shop.login(&AccountId::default()).await;
    assert_eq!(out, Err(StoreError::ClosedByUser));
    b.assert_closed();

    let b = bench();
    b.world.lock().unwrap().google_refused = true;
    let out = b.shop.login(&AccountId::default()).await;
    assert_eq!(out, Err(StoreError::LoginRefused));
    b.assert_closed();

    let b = bench();
    let out = b.shop.login(&AccountId::default()).await;
    assert!(matches!(out, Err(StoreError::Internal(_))));
    b.assert_closed();
}

#[tokio::test(start_paused = true)]
async fn logout_erases_the_profile() {
    let b = bench();
    assert_eq!(b.shop.logout(&AccountId::default()).await, Ok(()));
    assert_eq!(b.world.lock().unwrap().erased, 1);
}

#[tokio::test(start_paused = true)]
async fn open_for_user_returns_when_the_window_closes() {
    let b = bench();
    b.world.lock().unwrap().user_closes = true;
    let account = AccountId::default();
    let reason = Some(ActionReason::MarketingOptOut);
    assert_eq!(b.shop.open_for_user(&account, None, reason).await, Ok(()));
    assert!(b.visited()[0].ends_with("/account/settings/subscriptions"));
    b.assert_closed();
}

/// `core` abandons a call that takes too long: the window must not outlive it.
#[tokio::test(start_paused = true)]
async fn an_abandoned_call_closes_its_window() {
    let b = bench();
    let account = AccountId::default();
    let call = b.shop.open_for_user(&account, None, None);
    assert!(
        tokio::time::timeout(Duration::from_secs(1), call)
            .await
            .is_err()
    );
    b.assert_closed();
}

#[tokio::test(start_paused = true)]
async fn an_offer_from_another_store_is_refused() {
    let b = bench();
    let out = b
        .shop
        .owns(&AccountId::default(), &offer(StoreId::Epic, "x"))
        .await;
    assert!(matches!(out, Err(StoreError::Internal(_))));
    assert_eq!(b.world.lock().unwrap().opened, 0);
}

/// No window appears without a user gesture: only `login` and `open_for_user` may do so, even when
/// the page asks for a captcha or a login.
async fn background_calls_stay_hidden(connector: impl Connector, host: &str) {
    let store = connector.site().store;
    let b = Bench::new(connector);
    let (account, offer) = (AccountId::default(), offer(store, "42"));
    let data = RecoveryData {
        toggles: vec![Toggle {
            key: "a".into(),
            enabled: false,
        }],
    };
    for state in [
        json!({ "captcha": true }),
        json!({ "code": true }),
        json!({ "host": "other.test" }),
        json!({}),
    ] {
        b.everywhere(page(host, state));
        let _ = b.shop.session(&account).await;
        let _ = b.shop.inspect(&account, &offer).await;
        let _ = b.shop.owns(&account, &offer).await;
        let _ = b.claim(&offer).await;
        let _ = b.shop.settle(&account, &data).await;
    }
    {
        let world = b.world.lock().unwrap();
        assert!(world.opened >= 16);
        assert_eq!(world.shown, 0, "window shown without a gesture");
    }
    b.world.lock().unwrap().user_closes = true;
    let _ = b.shop.login(&account).await;
    let _ = b.shop.open_for_user(&account, None, None).await;
    assert_eq!(b.world.lock().unwrap().shown, 2);
}

#[tokio::test(start_paused = true)]
async fn only_login_and_open_for_user_show_a_window() {
    background_calls_stay_hidden(Gog, "www.gog.com").await;
    background_calls_stay_hidden(Epic::new(), "store.epicgames.com").await;
}

#[test]
fn requests_are_blocked_by_default_when_unreadable() {
    let site = &gog::SITE;
    for ok in [
        "https://www.gog.com/userData.json",
        "https://www.gog.com/carts",
        "https://www.gog.com/100%/x",
        "https://newassets.hcaptcha.com/x",
        "https://other.test/cart/x",
        "blob:https://www.gog.com/1",
        "data:text/plain,x",
    ] {
        assert!(site.allows_request(ok), "{ok}");
    }
    for ko in [
        "",
        "not an address",
        "https://",
        "http://www.gog.com/",
        "file:///C:/x",
        "ftp://www.gog.com/",
        "https://www.gog.com/cart/add",
        "https://cart.gog.com/",
        "https://www.gog.com/en/Checkout?x=1",
        "https://www.gog.com/%63art/x",
        "https://www.gog.com/%2563art/x",
        "https://www.gog.com/cart%2Fx",
        "https://www.gog.com/x%5Ccart",
        "https://www.gog.com//cart",
        "https://www.gog.com/cart;x=1",
        "https://www.gog.com/cart#x",
        "https://www.gog.com./cart",
        "https://cart.gog.com./",
    ] {
        assert!(!site.allows_request(ko), "{ko}");
    }
}

/// Checked on the configuration: tests never show a window.
#[test]
fn only_a_user_window_is_shown_focused_and_in_the_taskbar() {
    let look = |shown| Look {
        visible: shown,
        focused: shown,
        in_taskbar: shown,
    };
    assert_eq!(Look::of(View::Hidden), look(false));
    assert_eq!(Look::of(View::AsUser), look(false));
    assert_eq!(Look::of(View::Visible), look(true));
}

#[test]
fn a_language_is_established_only_when_every_sign_agrees() {
    let french = Language {
        codes: &["fr"],
        js: "",
        what: "language",
    };
    let spoken = |langs: &[&str]| {
        let langs: Vec<String> = langs.iter().map(|l| (*l).to_owned()).collect();
        french.is_spoken(&langs)
    };
    for ok in [&["fr"][..], &["fr-FR"], &["FR_ca", "fr"]] {
        assert!(spoken(ok), "{ok:?}");
    }
    for ko in [
        &[][..],
        &["de"],
        &["fr", "en"],
        &["fry"],
        &["frr-DE"],
        &[""],
    ] {
        assert!(!spoken(ko), "{ko:?}");
    }
}

/// Users read in their own language; only the pages read by razzia impose one.
#[test]
fn pages_shown_to_the_user_impose_no_language() {
    let imposes = |url: Url| {
        let url = url.as_str().to_lowercase();
        ["/fr", "/en/", "/en#", "2ffr", "lang="]
            .iter()
            .any(|sign| url.contains(sign))
    };
    let reasons = [
        None,
        Some(ActionReason::SessionExpired),
        Some(ActionReason::AcceptTerms),
        Some(ActionReason::MarketingOptOut),
    ];
    for connector in [&Gog as &dyn Connector, &Epic::new()] {
        let offer = offer(connector.site().store, "game-1");
        assert!(!imposes(connector.login_url()));
        for reason in reasons {
            for offer in [None, Some(&offer)] {
                let url = connector.user_url(offer, reason).unwrap();
                assert!(connector.site().allows(&url), "{url}");
                assert!(!imposes(url.clone()), "{url}");
            }
        }
        assert!(imposes(connector.owns_url(&offer).unwrap()));
        assert!(imposes(connector.inspect_url(&offer).unwrap()));
        assert!(imposes(connector.claim_url(&offer).unwrap()));
    }
}

#[test]
fn ownership_is_logged_in_one_word() {
    use crate::shop::word;
    assert_eq!(word(&Ok(Ownership::Owned)), "yes");
    assert_eq!(word(&Ok(Ownership::NotOwned)), "no");
    let failed = Err(StoreError::StoreChanged { what: "library" });
    assert_eq!(word(&failed), "unknown");
}

#[test]
fn a_session_is_logged_in_one_word() {
    use crate::shop::session_word;
    assert_eq!(session_word(&Ok(SessionStatus::Connected)), "connected");
    assert_eq!(
        session_word(&Ok(SessionStatus::Disconnected)),
        "disconnected"
    );
    assert_eq!(session_word(&Err(StoreError::Network)), "unknown");
}
