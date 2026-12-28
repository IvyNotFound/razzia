use super::*;
use crate::epic::*;
use razzia_contracts::money::Money;

const SLUG: &str = "jeu-1a2b3c";
const REF: &str = "aaaa-bbbb";

/// Texte public d'Epic, relevé sur la page de commande le 2026-12-27.
pub(super) const TITLE: &str = "Informations sur le droit de rétractation";
pub(super) const BODY: &str = "En sélectionnant « J'accepte », vous donnez votre consentement à la livraison immédiate ou l'accès au contenu numérique ou à l'abonnement que vous achetez. Ce faisant, vous perdrez votre droit de résiliation de 14 jours accordé par la loi, dès que la livraison ou l'accès se produit. Cela n'affecte aucun droit contractuel exprès que vous pourriez autrement avoir.";

/// Mention inventée : le texte réel n'est connu que par son empreinte.
pub(super) const NOTICE: &str = "En choisissant ce bouton, vous affirmez avoir plus de 18 ans et avoir lu le CLUF de cette boutique imaginaire.";

/// Le connecteur, avec la mention des tests à la place de la vraie.
pub(super) fn epic(site: &'static Site) -> Epic {
    Epic {
        site,
        is_notice: |text| text == NOTICE,
    }
}

fn content() -> String {
    format!(r#"{BODY} <a href="https://www.epicgames.com/x" target="_blank">En savoir plus</a>"#)
}

/// Fenêtre affichée après le clic. Sa forme exacte n'a pas encore été relevée.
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

/// Période offerte, telle que la page la décrit.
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
            "gratuit en permanence",
            current(json!({ "original": null, "end": null })),
            NotFreeToKeep,
        ),
        (
            "DLC",
            product(json!({ "offer_type": "DLC" })),
            NotFreeToKeep,
        ),
        (
            "payant",
            current(json!({ "price": "PAID", "raw": 1011 })),
            TotalNotZero,
        ),
        ("expirée", current(json!({ "end": past })), Unavailable),
        (
            "pas en vente",
            current(json!({ "kind": "COMING_SOON" })),
            Unavailable,
        ),
        (
            "page absente",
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
        product(json!({ "slug": "autre" })),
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
    // Le libellé change pendant que la page se remplit : seul l'état stable compte.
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
            product(json!({ "slug": "autre", "buttons": [label] })),
        );
        let owned = b.shop.owns(&account, &game()).await;
        assert!(matches!(owned, Err(StoreError::StoreChanged { .. })));
        let claimed = b.claim(&game()).await;
        assert!(matches!(claimed, Err(StoreError::StoreChanged { .. })));
        assert_eq!(b.count(CLICK_JS), 0);
    }
    // Page retirée : ni possédé, ni non possédé.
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

    // Sans bouton de refus clair, ou si le refus reste sans effet.
    for replies in [[state(true, false)], [state(true, true)]] {
        let b = bench();
        b.set(COOKIES_JS, replies);
        let out = b.claim(&game()).await;
        assert!(matches!(out, Err(StoreError::StoreChanged { .. })));
        assert!(b.guard.proofs.lock().unwrap().is_empty());
        assert_eq!(b.count(CLICK_JS), 0);
    }
}

/// Un bandeau tardif se réessaie au contrôle suivant ; un texte à accepter, non.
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
    assert!(matches!(out, Err(StoreError::StoreChanged { what }) if what.contains("cookies")));
    assert!(b.guard.proofs.lock().unwrap().is_empty());
}

/// Un montant qui change pendant le chargement n'est jamais présenté au garde.
#[tokio::test(start_paused = true)]
async fn the_order_is_read_once_it_stops_changing() {
    let amount = |a: &str| Reply::Value(order(json!({ "amounts": [a] })));
    let b = bench();
    b.set(ORDER_JS, [amount("0,00 €"), amount("8,99 €")]);
    let refused = stopped(FailureReason::TotalNotZero);
    assert_eq!(b.claim(&game()).await, refused);
    assert_eq!(b.guard.proofs.lock().unwrap().len(), 1);
}

/// Le journal décrit la fenêtre par des nombres, sans en citer un mot.
#[test]
fn the_window_shape_quotes_nothing() {
    let shape = |body| shape(&dialog(body)).unwrap();
    assert_eq!(
        shape(BODY),
        "2 boutons dont 1 d'acceptation, 0 cases, 1 titres, 4 lignes, renonciation reconnue"
    );
    assert_eq!(
        shape("Débit de 8,99 € pour pseudo42"),
        "2 boutons dont 1 d'acceptation, 0 cases, 1 titres, 4 lignes, renonciation non reconnue"
    );
}

/// Titre exigé sur la page de commande, tel qu'il a été transmis au script.
fn expected_title(b: &Bench<Epic>) -> String {
    let world = b.world.lock().unwrap();
    let js = world.evals.iter().find(|js| js.contains(ORDER_JS)).unwrap();
    let args = js.split("const ARGS = ").nth(1).unwrap();
    let args = args.split(";\n").next().unwrap();
    let args: Value = serde_json::from_str(args).unwrap();
    args["title"].as_str().unwrap().to_owned()
}

/// Epic traduit certains titres sur la commande, mais pas sur la page produit.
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

    // Autre offre, réponse vide ou panne : le titre de la page produit reste exigé.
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

/// La mention sous le bouton engage l'utilisateur : la même, ou c'est à lui de décider.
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
    assert!(matches!(out, Err(StoreError::StoreChanged { what }) if what.contains("mention")));
    assert!(b.guard.proofs.lock().unwrap().is_empty());

    // En production, c'est l'empreinte des contrats qui décide.
    assert!(!(Epic::new().is_notice)(NOTICE));
}

const PRODUCT_LANGUAGE: Result<ClaimOutcome, StoreError> = Err(StoreError::StoreChanged {
    what: "langue de la page produit Epic, français attendu",
});
const ORDER_LANGUAGE: Result<ClaimOutcome, StoreError> = Err(StoreError::StoreChanged {
    what: "langue de la commande Epic, français attendu",
});

/// Le nombre de pages demandées dans une autre langue avant que le français n'arrive.
fn foreign_pages(b: &Bench<Epic>, french_first: bool, pages: usize) {
    let mut replies = vec![];
    if french_first {
        replies.push(Reply::Value(json!(["fr"])));
    }
    // Une page étrangère est relue huit fois avant d'être jugée.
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

    // Une seconde page étrangère arrête tout, même si une troisième aurait été en français.
    let b = bench();
    foreign_pages(&b, false, 2);
    assert_eq!(b.claim(&game()).await, PRODUCT_LANGUAGE);
    assert_eq!(b.visited(), [first.clone(), product.clone()]);
    assert_eq!(b.count(PRODUCT_JS), 0);

    let b = bench();
    foreign_pages(&b, true, 2);
    assert_eq!(b.claim(&game()).await, ORDER_LANGUAGE);
    assert_eq!(b.visited(), [first, order, again]);
    // Rien n'est touché avant la langue, pas même le bandeau de cookies.
    assert_eq!(b.count(COOKIES_JS) + b.count(ORDER_JS), 0);
    assert_eq!(b.count(CLICK_JS), 0);
    assert!(b.guard.proofs.lock().unwrap().is_empty());
}

/// La page a changé de langue entre la vérification et le relevé.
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

/// Une réponse perdue n'est pas un refus : ne pas cliquer deux fois, laisser `owns` conclure.
#[tokio::test(start_paused = true)]
async fn an_acceptance_without_an_answer_is_never_repeated() {
    let b = bench();
    b.value(DIALOG_JS, dialog(BODY));
    b.set(ACCEPT_JS, [Reply::Silence]);
    assert_eq!(b.claim(&game()).await, Ok(ClaimOutcome::Clicked));
    assert_eq!((b.count(CLICK_JS), b.count(ACCEPT_JS)), (1, 1));
}

/// Un refus de la page veut dire qu'aucun clic n'a eu lieu : relire, puis réessayer.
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
    // Toujours refusée : l'utilisateur doit finir.
    let b = bench();
    b.value(DIALOG_JS, dialog(BODY));
    b.value(ACCEPT_JS, json!(false));
    let terms = Err(StoreError::Action(ActionReason::AcceptTerms));
    assert_eq!(b.claim(&game()).await, terms);
}

/// Machine très chargée : chaque lecture prend presque les 5 s permises. La renonciation reconnue ne
/// doit pas être abandonnée parce que l'attente se termine entre sa lecture et son acceptation.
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

/// Limite ferme : une page qui refuse sans cesse finit par être rendue à l'utilisateur.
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
    // Une fenêtre inconnue n'a pas droit à ce délai.
    let b = bench();
    b.value(DIALOG_JS, dialog("Autre texte."));
    let start = tokio::time::Instant::now();
    assert_eq!(b.claim(&game()).await, terms);
    assert!(start.elapsed().as_secs() < 20);
}
