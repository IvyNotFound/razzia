use super::*;
use crate::epic::*;
use razzia_contracts::money::Money;

const SLUG: &str = "jeu-1a2b3c";
const REF: &str = "aaaa-bbbb";

/// Public Epic text, taken from the order page on 2026-12-27.
pub(super) const TITLE: &str = "Informations sur le droit de rétractation";
pub(super) const BODY: &str = "En sélectionnant « J'accepte », vous donnez votre consentement à la livraison immédiate ou l'accès au contenu numérique ou à l'abonnement que vous achetez. Ce faisant, vous perdrez votre droit de résiliation de 14 jours accordé par la loi, dès que la livraison ou l'accès se produit. Cela n'affecte aucun droit contractuel exprès que vous pourriez autrement avoir.";

/// Invented notice: the real text is only known by its fingerprint.
pub(super) const NOTICE: &str = "En choisissant ce bouton, vous affirmez avoir plus de 18 ans et avoir lu le CLUF de cette boutique imaginaire.";

/// The connector, with the tests' notice in place of the real one.
pub(super) fn epic(site: &'static Site) -> Epic {
    Epic {
        site,
        is_notice: |text| text == NOTICE,
        accounts: None,
        ..Epic::new()
    }
}

fn content() -> String {
    format!(r#"{BODY} <a href="https://www.epicgames.com/x" target="_blank">En savoir plus</a>"#)
}

/// Dialog shown after the click. Its exact shape had not been recorded yet.
fn dialog(body: &str) -> Value {
    json!({ "windows": 1, "dialog": {
        "accepts": 1, "boxes": 0, "titles": 1, "buttons": ["Annuler", "J'accepte"],
        "text": format!("{TITLE}\n\n{body} En savoir plus\n\nAnnuler\nJ'accepte"),
    }})
}

fn edit(mut v: Value, changes: Value) -> Value {
    for (key, value) in changes.as_object().unwrap() {
        v[key] = value.clone();
    }
    v
}

/// Giveaway period, as the page describes it.
fn period(changes: Value) -> Value {
    edit(
        json!({
            "kind": "AVAILABLE", "since": "2026-01-01T00:00:00Z",
            "sandbox_id": "aaaa", "offer_id": "bbbb", "price": "CLAIM", "raw": 0,
            "currency": "EUR", "decimals": 2, "original": "13,49\u{a0}€",
            "end": later().to_rfc3339(),
        }),
        changes,
    )
}

fn product(changes: Value) -> Value {
    let next = period(json!({
        "since": later().to_rfc3339(), "price": "PAID", "raw": 1349, "original": null, "end": null,
    }));
    edit(
        json!({
            "langs": ["fr"], "slug": SLUG, "missing": false, "title": "Jeu", "offer_type": "BASE_GAME",
            "sandbox_id": "aaaa", "offer_id": "bbbb",
            "cover": "https://cdn1.epicgames.com/spt-assets/x/jeu.png",
            "timeline": [period(json!({})), next], "buttons": ["Obtenir"],
        }),
        changes,
    )
}

fn current(changes: Value) -> Value {
    product(json!({ "timeline": [period(changes)] }))
}

fn order(changes: Value) -> Value {
    edit(
        json!({
            "langs": ["fr"], "offers": [format!("1-{REF}")], "titled": true,
            "amounts": ["0,00 €"], "unknown": {}, "notices": [NOTICE], "frames": 0, "cookies": 0, "asks": 0,
            "buttons": 1, "enabled": true, "boxes": 0,
        }),
        changes,
    )
}

fn listed(offer: &str, title: &str) -> Value {
    json!({ "sandbox": "aaaa", "offer": offer, "title": title })
}

fn game() -> Offer {
    let mut game = offer(StoreId::Epic, SLUG);
    game.claim_ref = Some(REF.into());
    game
}

fn bench() -> Bench<Epic> {
    let b = Bench::new(epic(&SITE));
    b.value(SESSION_JS, json!({ "nav": "true", "root": true }));
    b.value(LANG_JS, json!(["fr"]));
    b.value(PRODUCT_JS, product(json!({})));
    b.value(CATALOG_JS, listed("bbbb", "Jeu"));
    b.value(ORDER_JS, order(json!({})));
    b.value(WAIVER_JS, json!({ "title": TITLE, "content": content() }));
    b.value(COOKIES_JS, json!({ "asked": false, "refusable": false }));
    b.value(CLICK_JS, json!(true));
    b.value(DIALOG_JS, json!({ "dialog": null, "windows": 0 }));
    b.value(ACCEPT_JS, json!(true));
    b.value(DONE_JS, json!(0));
    *b.guard.offer.lock().unwrap() = Some(game());
    b
}

fn stopped(reason: FailureReason) -> Result<ClaimOutcome, StoreError> {
    Ok(ClaimOutcome::Stopped(Refusal::NotFree(reason)))
}

#[tokio::test(start_paused = true)]
async fn inspect_completes_the_offer_from_the_product_page() {
    let b = bench();
    let mut seen = offer(StoreId::Epic, SLUG);
    seen.ends_at = None;
    let out = b.shop.inspect(&AccountId::default(), &seen).await;
    let Ok(Confirmation::Confirmed(offer)) = out else {
        panic!("{out:?}");
    };
    assert_eq!(offer.claim_ref.as_deref(), Some(REF));
    assert_eq!(
        offer.original_price,
        Some(Money {
            minor: 1349,
            currency: "EUR".into()
        })
    );
    assert!(offer.ends_at.is_some());
    assert!(offer.cover_url.is_some());
    assert_eq!(offer.id, seen.id);
    b.assert_closed();
}

#[tokio::test(start_paused = true)]
async fn only_a_paid_game_given_away_is_confirmed() {
    use FailureReason::*;
    let past = (Utc::now() - TimeDelta::minutes(1)).to_rfc3339();
    let cases = [
        (
            "permanently free",
            current(json!({ "original": null, "end": null })),
            NotFreeToKeep,
        ),
        (
            "DLC",
            product(json!({ "offer_type": "DLC" })),
            NotFreeToKeep,
        ),
        (
            "paid",
            current(json!({ "price": "PAID", "raw": 1011 })),
            TotalNotZero,
        ),
        ("expired", current(json!({ "end": past })), Unavailable),
        (
            "not on sale",
            current(json!({ "kind": "COMING_SOON" })),
            Unavailable,
        ),
        (
            "missing page",
            product(json!({ "missing": true, "title": null, "buttons": [] })),
            Unavailable,
        ),
    ];
    for (name, page, reason) in cases {
        let b = bench();
        b.value(PRODUCT_JS, page);
        let out = b.shop.inspect(&AccountId::default(), &game()).await;
        assert_eq!(out, Ok(Confirmation::Rejected(reason)), "{name}");
        assert_eq!(b.claim(&game()).await, stopped(reason), "{name}");
        assert_eq!(b.count(CLICK_JS), 0, "{name}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_changed_product_page_is_an_error() {
    for page in [
        json!({}),
        product(json!({ "title": null })),
        product(json!({ "slug": "other" })),
        product(json!({ "buttons": ["Autre chose"] })),
        product(json!({ "buttons": ["Obtenir", "Obtenir"] })),
        product(json!({ "timeline": [] })),
        product(json!({ "offer_id": "../x" })),
        current(json!({ "original": "13.49 $" })),
        current(json!({ "currency": "USD" })),
        current(json!({ "offer_id": "cccc" })),
    ] {
        let b = bench();
        b.value(PRODUCT_JS, page.clone());
        let out = b.shop.inspect(&AccountId::default(), &game()).await;
        assert!(
            matches!(out, Err(StoreError::StoreChanged { .. })),
            "{page}"
        );
        b.assert_closed();
    }
}

#[tokio::test(start_paused = true)]
async fn ownership_is_read_on_the_product_button() {
    let account = AccountId::default();
    let b = bench();
    for (label, owned) in [
        ("Dans la bibliothèque", Ownership::Owned),
        ("Obtenir", Ownership::NotOwned),
        ("Acheter maintenant", Ownership::NotOwned),
    ] {
        b.value(PRODUCT_JS, product(json!({ "buttons": [label] })));
        assert_eq!(b.shop.owns(&account, &game()).await, Ok(owned));
    }
    // The label changes while the page fills in: only the settled state counts.
    let label = |l: &str| Reply::Value(product(json!({ "buttons": [l] })));
    b.set(
        PRODUCT_JS,
        [label("Obtenir"), label("Dans la bibliothèque")],
    );
    let owned = b.shop.owns(&account, &game()).await;
    assert_eq!(owned, Ok(Ownership::Owned));
    assert_eq!(b.claim(&game()).await, Ok(ClaimOutcome::AlreadyOwned));
    assert_eq!(b.count(CLICK_JS), 0);
}

#[tokio::test(start_paused = true)]
async fn unknown_terms_stop_before_the_guard() {
    let terms = Err(StoreError::Action(ActionReason::AcceptTerms));
    let b = bench();
    let more = format!("{} Vous serez débité.", content());
    b.value(WAIVER_JS, json!({ "title": TITLE, "content": more }));
    assert_eq!(b.claim(&game()).await, terms);
    b.value(WAIVER_JS, json!({ "title": null, "content": null }));
    assert_eq!(b.claim(&game()).await, terms);
    let b = bench();
    for asks in [json!({ "boxes": 1 }), json!({ "asks": 1 })] {
        b.value(ORDER_JS, order(asks));
        assert_eq!(b.claim(&game()).await, terms);
    }
    assert!(b.guard.proofs.lock().unwrap().is_empty());
    assert_eq!(b.count(CLICK_JS), 0);
}

#[tokio::test(start_paused = true)]
async fn the_order_must_be_for_the_confirmed_offer() {
    let mismatch = stopped(FailureReason::ProofMismatch);
    let mut other = game();
    other.claim_ref = Some("aaaa-cccc".into());
    assert_eq!(bench().claim(&other).await, mismatch);
    for page in [
        json!({ "offers": ["1-aaaa-cccc"] }),
        json!({ "offers": [format!("1-{REF}"), "1-aaaa-cccc"] }),
        json!({ "titled": false }),
    ] {
        let b = bench();
        b.value(ORDER_JS, order(page.clone()));
        assert_eq!(b.claim(&game()).await, mismatch, "{page}");
        assert_eq!(b.count(CLICK_JS), 0);
    }
    for page in [json!({ "enabled": false }), json!({ "amounts": [] })] {
        let b = bench();
        b.value(ORDER_JS, order(page.clone()));
        let out = b.claim(&game()).await;
        assert!(
            matches!(out, Err(StoreError::StoreChanged { .. })),
            "{page}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn blocked_pages_stop_every_operation() {
    let host = "store.epicgames.com";
    let action = StoreError::Action;
    let cases = [
        (
            page(host, json!({ "captcha": true })),
            action(ActionReason::Captcha),
        ),
        (
            page(host, json!({ "interstitial": true, "status": 403 })),
            action(ActionReason::Captcha),
        ),
        (
            page(host, json!({ "code": true })),
            action(ActionReason::TwoFactor),
        ),
        (
            page("www.epicgames.com", json!({})),
            action(ActionReason::SessionExpired),
        ),
        (
            page("chromewebdata", json!({ "protocol": "chrome-error:" })),
            StoreError::Network,
        ),
        (Reply::Silence, StoreError::Network),
    ];
    let account = AccountId::default();
    for (reply, error) in cases {
        let b = bench();
        b.everywhere(reply);
        assert_eq!(b.claim(&game()).await, Err(error.clone()));
        assert_eq!(b.shop.session(&account).await, Err(error.clone()));
        assert_eq!(b.shop.owns(&account, &game()).await, Err(error.clone()));
        assert_eq!(b.shop.inspect(&account, &game()).await, Err(error));
        b.assert_closed();
    }
}

#[tokio::test(start_paused = true)]
async fn disconnected_needs_two_signs() {
    let account = AccountId::default();
    let b = bench();
    b.value(SESSION_JS, json!({ "nav": "false", "root": false }));
    let out = b.shop.session(&account).await;
    assert_eq!(out, Ok(SessionStatus::Disconnected));
    let expired = Err(StoreError::Action(ActionReason::SessionExpired));
    assert_eq!(b.claim(&game()).await, expired);
    for unreadable in [
        json!({ "nav": "false", "root": true }),
        json!({ "nav": null, "root": false }),
        json!({ "nav": "", "root": null }),
    ] {
        b.value(SESSION_JS, unreadable);
        let out = b.shop.session(&account).await;
        assert!(matches!(out, Err(StoreError::StoreChanged { .. })));
    }
}

#[tokio::test(start_paused = true)]
async fn a_zero_order_is_clicked_once_then_the_known_waiver_accepted() {
    let b = bench();
    b.set(
        DIALOG_JS,
        [
            Reply::Value(json!({ "dialog": null, "windows": 0 })),
            Reply::Value(dialog(BODY)),
        ],
    );
    b.set(
        DONE_JS,
        [
            Reply::Value(json!(0)),
            Reply::Value(json!(0)),
            Reply::Value(json!(1)),
        ],
    );
    assert_eq!(b.claim(&game()).await, Ok(ClaimOutcome::Clicked));
    assert_eq!(b.count(CLICK_JS), 1);
    assert_eq!(b.count(ACCEPT_JS), 1);
    let order = format!("https://store.epicgames.com/purchase?offers=1-{REF}");
    assert_eq!(b.visited().last(), Some(&order));
}

#[tokio::test(start_paused = true)]
async fn another_window_after_the_click_is_never_accepted() {
    let terms = Err(StoreError::Action(ActionReason::AcceptTerms));
    let with =
        |changes| json!({ "windows": 1, "dialog": edit(dialog(BODY)["dialog"].clone(), changes) });
    for window in [
        dialog("Vous acceptez d'être débité de 8,99 €."),
        dialog(&format!("{BODY} Et de recevoir des offres.")),
        with(json!({ "boxes": 1 })),
        with(json!({ "accepts": 2 })),
        with(json!({ "buttons": ["J'accepte"] })),
        with(
            json!({ "buttons": ["Payer", "J'accepte"], "text": format!("{TITLE}\n\n{BODY}\n\nPayer\nJ'accepte") }),
        ),
        with(json!({ "text": "" })),
    ] {
        let b = bench();
        b.value(DIALOG_JS, window.clone());
        assert_eq!(b.claim(&game()).await, terms, "{window}");
        assert_eq!(b.count(CLICK_JS), 1);
        assert_eq!(b.count(ACCEPT_JS), 0, "{window}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_captcha_after_the_click_stops_there() {
    let b = bench();
    let captcha = page("store.epicgames.com", json!({ "captcha": true }));
    b.set(DIALOG_JS, [captcha]);
    let out = b.claim(&game()).await;
    assert_eq!(out, Err(StoreError::Action(ActionReason::Captcha)));
    assert_eq!((b.count(CLICK_JS), b.count(ACCEPT_JS)), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn anything_but_a_zero_total_is_refused() {
    let (paid, unreadable) = (FailureReason::TotalNotZero, FailureReason::TotalUnreadable);
    for (page, reason) in [
        (json!({ "amounts": ["4,49 €"] }), paid),
        (json!({ "amounts": ["0,00 €", "4,49 €"] }), paid),
        (json!({ "amounts": ["0,00 €", "0,00 €/mois 1"] }), paid),
        (json!({ "amounts": ["O,OO €"] }), unreadable),
        (json!({ "unknown": { "texte": 1 } }), unreadable),
        (json!({ "frames": 1 }), unreadable),
        (json!({ "amounts": ["0,00 €", "0,00 €"] }), unreadable),
    ] {
        let b = bench();
        b.value(ORDER_JS, order(page.clone()));
        assert_eq!(b.claim(&game()).await, stopped(reason), "{page}");
        assert_eq!(b.count(CLICK_JS), 0, "{page}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_refusal_or_a_changed_order_never_goes_further() {
    let mut b = bench();
    b.guard.dry_run = true;
    let out = b.claim(&game()).await;
    assert_eq!(out, Ok(ClaimOutcome::Stopped(Refusal::DryRun)));
    assert_eq!(b.count(CLICK_JS), 0);

    let b = bench();
    b.value(CLICK_JS, json!(false));
    let out = b.claim(&game()).await;
    assert!(matches!(out, Err(StoreError::StoreChanged { .. })));
    assert_eq!((b.count(CLICK_JS), b.count(ACCEPT_JS)), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn another_game_says_nothing_about_this_one() {
    let account = AccountId::default();
    for label in ["Dans la bibliothèque", "Obtenir"] {
        let b = bench();
        b.value(
            PRODUCT_JS,
            product(json!({ "slug": "other", "buttons": [label] })),
        );
        let owned = b.shop.owns(&account, &game()).await;
        assert!(matches!(owned, Err(StoreError::StoreChanged { .. })));
        let claimed = b.claim(&game()).await;
        assert!(matches!(claimed, Err(StoreError::StoreChanged { .. })));
        assert_eq!(b.count(CLICK_JS), 0);
    }
    // Page withdrawn: neither owned nor not owned.
    let b = bench();
    b.value(
        PRODUCT_JS,
        product(json!({ "missing": true, "title": null, "buttons": [] })),
    );
    let owned = b.shop.owns(&account, &game()).await;
    assert!(matches!(owned, Err(StoreError::StoreChanged { .. })));
}

#[tokio::test(start_paused = true)]
async fn a_cookie_banner_is_refused_or_stops_the_claim_before_the_guard() {
    let state = |asked, refusable| Reply::Value(json!({ "asked": asked, "refusable": refusable }));
    let b = bench();
    b.set(
        COOKIES_JS,
        [state(true, true), state(true, true), state(false, false)],
    );
    assert_eq!(b.claim(&game()).await, Ok(ClaimOutcome::Clicked));

    // No clear refuse button, or a refusal that has no effect.
    for replies in [[state(true, false)], [state(true, true)]] {
        let b = bench();
        b.set(COOKIES_JS, replies);
        let out = b.claim(&game()).await;
        assert!(matches!(out, Err(StoreError::StoreChanged { .. })));
        assert!(b.guard.proofs.lock().unwrap().is_empty());
        assert_eq!(b.count(CLICK_JS), 0);
    }
}

/// A late banner is retried at the next check; terms to accept are not.
#[tokio::test(start_paused = true)]
async fn a_late_cookie_banner_is_refused_again_and_never_taken_for_terms() {
    let with = |n| Reply::Value(order(json!({ "cookies": n })));
    let b = bench();
    b.set(ORDER_JS, [with(1), with(1), with(0)]);
    assert_eq!(b.claim(&game()).await, Ok(ClaimOutcome::Clicked));
    assert_eq!(b.count(COOKIES_JS), 2);

    let b = bench();
    b.set(ORDER_JS, [with(1)]);
    let out = b.claim(&game()).await;
    assert!(matches!(out, Err(StoreError::StoreChanged { what }) if what.contains("cookie")));
    assert!(b.guard.proofs.lock().unwrap().is_empty());
}

/// An amount that changes during loading is never submitted to the guard.
#[tokio::test(start_paused = true)]
async fn the_order_is_read_once_it_stops_changing() {
    let amount = |a: &str| Reply::Value(order(json!({ "amounts": [a] })));
    let b = bench();
    b.set(ORDER_JS, [amount("0,00 €"), amount("8,99 €")]);
    let refused = stopped(FailureReason::TotalNotZero);
    assert_eq!(b.claim(&game()).await, refused);
    assert_eq!(b.guard.proofs.lock().unwrap().len(), 1);
}

/// The log describes the dialog with numbers, without quoting a word of it.
#[test]
fn the_window_shape_quotes_nothing() {
    let shape = |body| shape(&dialog(body)).unwrap();
    assert_eq!(
        shape(BODY),
        "2 buttons including 1 to accept, 0 boxes, 1 headings, 4 lines, waiver recognised"
    );
    assert_eq!(
        shape("Débit de 8,99 € pour pseudo42"),
        "2 buttons including 1 to accept, 0 boxes, 1 headings, 4 lines, waiver not recognised"
    );
}

/// Bench of an order whose waiver has just been recognised.
fn accepted() -> Bench<Epic> {
    let b = bench();
    b.value(DIALOG_JS, dialog(BODY));
    b
}

fn place(host: &str, path: &str, status: u16) -> Value {
    json!({ "protocol": "https:", "host": host, "path": path, "status": status, "loaded": true })
}

const ORDER: (&str, &str, u16) = ("store.epicgames.com", "/purchase", 200);
const LOGIN_PAGE: (&str, &str, u16) = ("www.epicgames.com", "/id/login", 200);

/// Claims, then checks that nothing was clicked twice. Returns the time spent too.
async fn end_of(
    b: &Bench<Epic>,
    pages: &[(&str, &str, u16)],
) -> (Result<ClaimOutcome, StoreError>, f32) {
    let pages = pages
        .iter()
        .map(|(host, path, status)| place(host, path, *status));
    b.world.lock().unwrap().survey = pages.collect();
    let start = tokio::time::Instant::now();
    let out = b.claim(&game()).await;
    assert_eq!((b.count(CLICK_JS), b.count(ACCEPT_JS)), (1, 1));
    assert_eq!(b.guard.proofs.lock().unwrap().len(), 1);
    (out, start.elapsed().as_secs_f32())
}

/// The order ends on a known message or on the store: razzia leaves at once.
#[tokio::test(start_paused = true)]
async fn a_finished_order_is_left_at_once() {
    let b = accepted();
    b.set(DONE_JS, [0, 0, 1].map(|n| Reply::Value(json!(n))));
    let (out, message) = end_of(&b, &[ORDER]).await;
    assert_eq!(out, Ok(ClaimOutcome::Clicked));

    let (out, store) = end_of(&accepted(), &[ORDER, ("store.epicgames.com", "/fr/", 200)]).await;
    assert_eq!(out, Ok(ClaimOutcome::Clicked));

    let (out, never) = end_of(&accepted(), &[ORDER]).await;
    assert_eq!(out, Ok(ClaimOutcome::Clicked));
    // Same claim up to the acceptance: only the wait differs.
    assert!(
        (59.0..61.0).contains(&(never - message)),
        "{never} {message}"
    );
    assert!((message - store).abs() < 1.0, "{store} {message}");
}

/// Each page that needs the user stops the wait with its own reason, once it lasts.
#[tokio::test(start_paused = true)]
async fn the_wait_after_the_waiver_stops_on_what_needs_the_user() {
    let expired = Err(StoreError::Action(ActionReason::SessionExpired));
    let what = "error page after the order";
    let choice = ("www.epicgames.com", "/id/login/switch-account", 200);
    for (page, wanted) in [
        (LOGIN_PAGE, expired.clone()),
        (choice, expired),
        (
            ("store.epicgames.com", "/purchase", 500),
            Err(StoreError::StoreChanged { what }),
        ),
    ] {
        let (out, time) = end_of(&accepted(), &[ORDER, page]).await;
        assert_eq!(out, wanted, "{page:?}");
        assert!(time < 20.0, "{page:?}: {time}");
    }

    let b = accepted();
    let captcha = page("store.epicgames.com", json!({ "captcha": true }));
    b.set(DONE_JS, [Reply::Value(json!(0)), captcha]);
    let (out, _) = end_of(&b, &[ORDER]).await;
    assert_eq!(out, Err(StoreError::Action(ActionReason::Captcha)));

    // A detour through the login that comes back by itself is not the end.
    let detour = [
        ORDER,
        LOGIN_PAGE,
        LOGIN_PAGE,
        ORDER,
        ("store.epicgames.com", "/fr/", 200),
    ];
    let (out, _) = end_of(&accepted(), &detour).await;
    assert_eq!(out, Ok(ClaimOutcome::Clicked));
}

/// The page is looked at once more after a click, and only then.
#[tokio::test(start_paused = true)]
async fn the_page_is_told_after_a_click_only() {
    let b = bench();
    assert_eq!(b.claim(&game()).await, Ok(ClaimOutcome::Clicked));
    assert_eq!(b.world.lock().unwrap().surveys, 1);
    assert_eq!(b.count(CLICK_JS), 1);

    let mut b = bench();
    b.guard.dry_run = true;
    let dry = Ok(ClaimOutcome::Stopped(Refusal::DryRun));
    assert_eq!(b.claim(&game()).await, dry);
    assert_eq!(b.world.lock().unwrap().surveys, 0);
}

/// The real store: a closed session leads to the login page once, and to no click on a page that
/// is not recognised.
#[tokio::test(start_paused = true)]
async fn a_closed_session_only_visits_the_login_page() {
    let known = Epic::new().accounts.unwrap();
    assert_eq!(known.host, "www.epicgames.com");
    assert_eq!(known.path, "/id/login/switch-account");
    let b = Bench::new(Epic::new());
    b.value(SESSION_JS, json!({ "nav": "false", "root": false }));
    b.value(ACCOUNTS_JS, json!(null));
    let out = b.shop.session(&AccountId::default()).await;
    assert_eq!(out, Ok(SessionStatus::Disconnected));
    let visited = b.visited();
    assert_eq!(visited.len(), 2);
    assert_eq!(visited[0], "https://store.epicgames.com/fr/");
    assert!(visited[1].starts_with("https://www.epicgames.com/id/login?"));
    assert_eq!(b.count(CHOOSE_JS), 0);
    b.assert_closed();

    // An open session never goes there.
    let b = Bench::new(Epic::new());
    b.value(SESSION_JS, json!({ "nav": "true", "root": true }));
    let out = b.shop.session(&AccountId::default()).await;
    assert_eq!(out, Ok(SessionStatus::Connected));
    assert_eq!(b.visited().len(), 1);
}

/// Title required on the order page, as it was passed to the script.
fn expected_title(b: &Bench<Epic>) -> String {
    let world = b.world.lock().unwrap();
    let js = world.evals.iter().find(|js| js.contains(ORDER_JS)).unwrap();
    let args = js.split("const ARGS = ").nth(1).unwrap();
    let args = args.split(";\n").next().unwrap();
    let args: Value = serde_json::from_str(args).unwrap();
    args["title"].as_str().unwrap().to_owned()
}

/// Epic translates some titles on the order, but not on the product page.
#[tokio::test(start_paused = true)]
async fn the_order_title_comes_from_the_catalogue_for_the_exact_offer() {
    let b = bench();
    b.value(CATALOG_JS, listed("bbbb", " Messager  des morts "));
    assert_eq!(b.claim(&game()).await, Ok(ClaimOutcome::Clicked));
    assert_eq!(expected_title(&b), "Messager des morts");
    let out = b.shop.inspect(&AccountId::default(), &game()).await;
    let Ok(Confirmation::Confirmed(seen)) = out else {
        panic!("{out:?}");
    };
    assert_eq!(seen.title, "Messager des morts");

    // Another offer, empty answer or failure: the product page's title is still required.
    for reply in [
        Reply::Value(listed("cccc", "Autre jeu")),
        Reply::Value(edit(
            listed("bbbb", "Autre jeu"),
            json!({ "sandbox": "zzzz" }),
        )),
        Reply::Value(listed("bbbb", " ")),
        Reply::Value(json!({ "sandbox": null, "offer": null, "title": null })),
        Reply::Offline,
    ] {
        let b = bench();
        b.set(CATALOG_JS, [reply]);
        assert_eq!(b.claim(&game()).await, Ok(ClaimOutcome::Clicked));
        assert_eq!(expected_title(&b), "Jeu");
    }
}

/// The notice under the button binds the user: it is the same one, or the decision is theirs.
#[tokio::test(start_paused = true)]
async fn only_the_known_notice_lets_the_claim_go_on() {
    let changed = NOTICE.replace("plus de 18", "plus de 16");
    for notices in [json!([changed]), json!([NOTICE, NOTICE]), json!([""])] {
        let b = bench();
        b.value(ORDER_JS, order(json!({ "notices": notices })));
        let terms = Err(StoreError::Action(ActionReason::AcceptTerms));
        assert_eq!(b.claim(&game()).await, terms, "{notices}");
        assert!(b.guard.proofs.lock().unwrap().is_empty());
        assert_eq!(b.count(CLICK_JS), 0);
    }
    let b = bench();
    b.value(ORDER_JS, order(json!({ "notices": [] })));
    let out = b.claim(&game()).await;
    assert!(matches!(out, Err(StoreError::StoreChanged { what }) if what.contains("notice")));
    assert!(b.guard.proofs.lock().unwrap().is_empty());

    // In production, the fingerprint in the contracts decides.
    assert!(!(Epic::new().is_notice)(NOTICE));
}

const PRODUCT_LANGUAGE: Result<ClaimOutcome, StoreError> = Err(StoreError::StoreChanged {
    what: "Epic product page language, French expected",
});
const ORDER_LANGUAGE: Result<ClaimOutcome, StoreError> = Err(StoreError::StoreChanged {
    what: "Epic order language, French expected",
});

/// How many pages are requested in another language before French comes.
fn foreign_pages(b: &Bench<Epic>, french_first: bool, pages: usize) {
    let mut replies = vec![];
    if french_first {
        replies.push(Reply::Value(json!(["fr"])));
    }
    // A foreign page is read eight times before being judged.
    replies.extend(vec![Reply::Value(json!(["de"])); 8 * pages]);
    replies.push(Reply::Value(json!(["fr"])));
    b.set(LANG_JS, replies);
}

#[tokio::test(start_paused = true)]
async fn a_foreign_page_is_asked_again_in_french_once() {
    let product = format!("https://store.epicgames.com/p/{SLUG}?lang=fr");
    let order = format!("https://store.epicgames.com/purchase?offers=1-{REF}");

    let b = bench();
    assert_eq!(b.claim(&game()).await, Ok(ClaimOutcome::Clicked));
    let first = format!("https://store.epicgames.com/fr/p/{SLUG}");
    assert_eq!(b.visited(), [first.clone(), order.clone()]);

    let b = bench();
    foreign_pages(&b, false, 1);
    assert_eq!(b.claim(&game()).await, Ok(ClaimOutcome::Clicked));
    assert_eq!(b.visited(), [first.clone(), product.clone(), order.clone()]);

    let b = bench();
    foreign_pages(&b, true, 1);
    assert_eq!(b.claim(&game()).await, Ok(ClaimOutcome::Clicked));
    let again = format!("{order}&lang=fr");
    assert_eq!(b.visited(), [first.clone(), order.clone(), again.clone()]);
    assert_eq!(b.count(CLICK_JS), 1);

    // A second foreign page stops everything, even if a third one would have been in French.
    let b = bench();
    foreign_pages(&b, false, 2);
    assert_eq!(b.claim(&game()).await, PRODUCT_LANGUAGE);
    assert_eq!(b.visited(), [first.clone(), product.clone()]);
    assert_eq!(b.count(PRODUCT_JS), 0);

    let b = bench();
    foreign_pages(&b, true, 2);
    assert_eq!(b.claim(&game()).await, ORDER_LANGUAGE);
    assert_eq!(b.visited(), [first, order, again]);
    // Nothing is touched before the language, not even the cookie banner.
    assert_eq!(b.count(COOKIES_JS) + b.count(ORDER_JS), 0);
    assert_eq!(b.count(CLICK_JS), 0);
    assert!(b.guard.proofs.lock().unwrap().is_empty());
}

/// The page changed language between the check and the reading.
#[tokio::test(start_paused = true)]
async fn what_is_read_must_be_in_french_too() {
    for langs in [json!([]), json!(["de"]), json!(["fr", "de"])] {
        let b = bench();
        b.value(PRODUCT_JS, product(json!({ "langs": langs })));
        assert_eq!(b.claim(&game()).await, PRODUCT_LANGUAGE, "{langs}");
        let account = AccountId::default();
        assert!(b.shop.owns(&account, &game()).await.is_err(), "{langs}");
        assert!(b.shop.inspect(&account, &game()).await.is_err(), "{langs}");

        let b = bench();
        b.value(ORDER_JS, order(json!({ "langs": langs })));
        assert_eq!(b.claim(&game()).await, ORDER_LANGUAGE, "{langs}");
        assert_eq!(b.count(CLICK_JS), 0, "{langs}");
        assert!(b.guard.proofs.lock().unwrap().is_empty(), "{langs}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_session_is_read_again_on_the_french_page() {
    let b = bench();
    foreign_pages(&b, false, 1);
    b.set(
        SESSION_JS,
        [
            Reply::Value(json!({ "nav": "true", "root": true })),
            Reply::Value(json!({ "nav": "false", "root": false })),
        ],
    );
    let expired = StoreError::Action(ActionReason::SessionExpired);
    assert_eq!(b.claim(&game()).await, Err(expired));
}

/// A lost answer is not a refusal: do not click twice, let `owns` conclude.
#[tokio::test(start_paused = true)]
async fn an_acceptance_without_an_answer_is_never_repeated() {
    let b = bench();
    b.value(DIALOG_JS, dialog(BODY));
    b.set(ACCEPT_JS, [Reply::Silence]);
    assert_eq!(b.claim(&game()).await, Ok(ClaimOutcome::Clicked));
    assert_eq!((b.count(CLICK_JS), b.count(ACCEPT_JS)), (1, 1));
}

/// A refusal from the page means no click happened: read again, then retry.
#[tokio::test(start_paused = true)]
async fn a_window_still_changing_is_read_again_before_it_is_accepted() {
    let b = bench();
    b.value(DIALOG_JS, dialog(BODY));
    b.set(
        ACCEPT_JS,
        [Reply::Value(json!(false)), Reply::Value(json!(true))],
    );
    assert_eq!(b.claim(&game()).await, Ok(ClaimOutcome::Clicked));
    assert_eq!(b.count(ACCEPT_JS), 2);
    // Still refused: the user has to finish.
    let b = bench();
    b.value(DIALOG_JS, dialog(BODY));
    b.value(ACCEPT_JS, json!(false));
    let terms = Err(StoreError::Action(ActionReason::AcceptTerms));
    assert_eq!(b.claim(&game()).await, terms);
}

/// Very busy machine: each read takes almost the 5 s allowed. The recognised waiver must not be
/// given up because the wait ends between its reading and its acceptance.
#[tokio::test(start_paused = true)]
async fn a_known_waiver_in_sight_is_not_given_up() {
    let b = bench();
    let nothing = Reply::Value(json!({ "dialog": null, "windows": 0 }));
    b.set(
        DIALOG_JS,
        [nothing.clone(), nothing, Reply::Value(dialog(BODY))],
    );
    b.world.lock().unwrap().slow = Some((DIALOG_JS, std::time::Duration::from_millis(4900)));
    assert_eq!(b.claim(&game()).await, Ok(ClaimOutcome::Clicked));
    assert_eq!((b.count(CLICK_JS), b.count(ACCEPT_JS)), (1, 1));
}

/// Hard limit: a page that keeps refusing is eventually handed over to the user.
#[tokio::test(start_paused = true)]
async fn a_known_waiver_never_accepted_ends_after_a_minute() {
    let b = bench();
    b.value(DIALOG_JS, dialog(BODY));
    b.value(ACCEPT_JS, json!(false));
    let start = tokio::time::Instant::now();
    let terms = Err(StoreError::Action(ActionReason::AcceptTerms));
    assert_eq!(b.claim(&game()).await, terms);
    let seconds = start.elapsed().as_secs();
    assert!((60..75).contains(&seconds), "{seconds}");
    // An unknown dialog is not entitled to that delay.
    let b = bench();
    b.value(DIALOG_JS, dialog("Autre texte."));
    let start = tokio::time::Instant::now();
    assert_eq!(b.claim(&game()).await, terms);
    assert!(start.elapsed().as_secs() < 20);
}
