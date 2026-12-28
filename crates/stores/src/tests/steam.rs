use super::*;
use crate::steam::*;

const APP: &str = "424242";
const SUB: &str = "777";

fn edit(mut v: Value, changes: Value) -> Value {
    for (key, value) in changes.as_object().unwrap() {
        v[key] = value.clone();
    }
    v
}

fn order(changes: Value) -> Value {
    edit(
        json!({
            "langs": ["fr"], "path": format!("/app/{APP}/Contenu_invente/"), "gate": false, "owned": false,
            "needs": 1, "forms": 1, "named": [true], "action": "https://store.steampowered.com/freelicense/addfreelicense/",
            "method": "post", "subs": [SUB], "apps": [APP], "prices": ["0,--€"], "originals": ["5,99€"], "amounts": 2, "lasting": false,
            "labels": ["Ajouter au compte"], "link": format!("javascript:addToCart({SUB});"), "asks": 0,
        }),
        changes,
    )
}

fn answer(refused: bool) -> Value {
    let hint = if refused { "autre" } else { "aucune" };
    json!({ "added": true, "refused": refused, "hint": hint, "length": 0, "print": "0" })
}

fn game() -> Offer {
    let mut game = offer(StoreId::Steam, APP);
    game.claim_ref = Some(SUB.into());
    game
}

fn bench() -> Bench<Steam> {
    let b = Bench::new(Steam::new());
    b.value(SESSION_JS, json!({ "info": true, "id": true }));
    b.value(OWNED_JS, json!({ "status": 200, "owned": false }));
    b.value(LANG_JS, json!(["fr"]));
    b.value(ORDER_JS, order(json!({})));
    b.value(CLICK_JS, json!(true));
    b.value(
        "return !location.pathname.startsWith('/app/');",
        json!(true),
    );
    b.value(ANSWER_JS, answer(false));
    *b.guard.offer.lock().unwrap() = Some(game());
    b
}

fn stopped(reason: FailureReason) -> Result<ClaimOutcome, StoreError> {
    Ok(ClaimOutcome::Stopped(Refusal::NotFree(reason)))
}

fn asked(b: &Bench<Steam>) -> usize {
    b.guard.proofs.lock().unwrap().len()
}

#[tokio::test(start_paused = true)]
async fn a_free_licence_is_clicked_once_after_the_guard() {
    let b = bench();
    assert_eq!(b.claim(&game()).await, Ok(ClaimOutcome::Clicked));
    assert_eq!((b.count(CLICK_JS), asked(&b)), (1, 1));
    let total = FreeProof::Total {
        raw: Some("0,--€".into()),
    };
    assert_eq!(b.guard.proofs.lock().unwrap()[0], total);
    let product = format!("https://store.steampowered.com/app/{APP}/");
    assert_eq!(b.visited(), [product]);
    // En anglais, la page se lit aussi.
    let b = bench();
    b.value(LANG_JS, json!(["en"]));
    let english = json!({ "langs": ["en"], "labels": ["Add to Account"], "prices": ["$0.00"] });
    b.value(ORDER_JS, order(english));
    assert_eq!(b.claim(&game()).await, Ok(ClaimOutcome::Clicked));
}

/// Un DLC suit le même chemin, et c'est sa possession qui compte, pas celle du jeu de base.
#[tokio::test(start_paused = true)]
async fn a_dlc_is_added_for_itself() {
    let mut dlc = game();
    dlc.kind = OfferKind::Dlc;
    dlc.base_game = Some(BaseGame {
        product_ref: "111".into(),
        title: "Jeu de base inventé".into(),
        is_free: Some(false),
    });
    let b = bench();
    *b.guard.offer.lock().unwrap() = Some(dlc.clone());
    assert_eq!(b.claim(&dlc).await, Ok(ClaimOutcome::Clicked));
    let asked = format!(r#"{{"app":"{APP}","sub":"{SUB}"}}"#);
    assert_eq!(b.count(&asked), 1);
    let world = b.world.lock().unwrap();
    assert!(world.evals.iter().all(|js| !js.contains("111")));
}

#[tokio::test(start_paused = true)]
async fn the_dry_run_goes_to_the_button_and_never_clicks() {
    let mut b = bench();
    b.guard.dry_run = true;
    let out = b.claim(&game()).await;
    assert_eq!(out, Ok(ClaimOutcome::Stopped(Refusal::DryRun)));
    assert_eq!((b.count(CLICK_JS), asked(&b)), (0, 1));
}

#[tokio::test(start_paused = true)]
async fn anything_but_the_exact_free_form_is_left_alone() {
    let cart = "https://store.steampowered.com/cart/";
    let other = "https://autre.test/freelicense/addfreelicense/";
    for changes in [
        json!({ "action": cart }),
        json!({ "action": other }),
        json!({ "action": null }),
        json!({ "method": "get" }),
        json!({ "owned": true }),
        json!({ "forms": 2 }),
        json!({ "named": [] }),
        json!({ "named": [false] }),
        json!({ "named": [true, false] }),
        json!({ "subs": ["778"] }),
        json!({ "subs": [SUB, SUB] }),
        json!({ "apps": ["1"] }),
        json!({ "apps": [] }),
        json!({ "labels": ["Ajouter au panier"] }),
        json!({ "labels": ["Ajouter au compte", "Acheter"] }),
        json!({ "labels": [] }),
        json!({ "link": "javascript:addToCart(778);" }),
        json!({ "link": cart }),
        json!({ "link": null }),
        json!({ "path": "/app/1/" }),
        json!({ "path": format!("/bundle/{APP}/") }),
        json!({ "langs": ["de"] }),
        json!({ "langs": [] }),
    ] {
        let b = bench();
        b.value(ORDER_JS, order(changes.clone()));
        let out = b.claim(&game()).await;
        assert!(
            matches!(out, Err(StoreError::StoreChanged { .. })),
            "{changes} {out:?}"
        );
        assert_eq!((b.count(CLICK_JS), asked(&b)), (0, 0), "{changes}");
    }
}

#[tokio::test(start_paused = true)]
async fn only_one_zero_price_without_any_other_amount_is_free() {
    use FailureReason::*;
    for (changes, reason) in [
        (json!({ "prices": ["5,99€"] }), TotalNotZero),
        (json!({ "prices": ["Gratuit"] }), TotalUnreadable),
        (json!({ "prices": [] }), TotalUnreadable),
        (json!({ "prices": ["0,--€", "0,--€"] }), TotalUnreadable),
        (json!({ "originals": [] }), TotalUnreadable),
        (json!({ "originals": ["Gratuit"] }), TotalUnreadable),
        (json!({ "originals": ["0,--€"] }), TotalUnreadable),
        (json!({ "originals": ["5,99"] }), TotalUnreadable),
        (json!({ "originals": ["5,99€", "3,99€"] }), TotalUnreadable),
        (json!({ "lasting": true }), TotalUnreadable),
        (json!({ "amounts": 3 }), TotalUnreadable),
        (json!({ "amounts": 1 }), TotalUnreadable),
        (
            json!({ "forms": 0, "action": null, "subs": [], "apps": [] }),
            Unavailable,
        ),
    ] {
        let b = bench();
        b.value(ORDER_JS, order(changes.clone()));
        assert_eq!(b.claim(&game()).await, stopped(reason), "{changes}");
        assert_eq!(b.count(CLICK_JS), 0, "{changes}");
        let seen = b.shop.inspect(&AccountId::default(), &game()).await;
        assert_eq!(seen, Ok(Confirmation::Rejected(reason)), "{changes}");
    }
    for bad in [None, Some(""), Some("7a"), Some("0777"), Some("7 or 1")] {
        let b = bench();
        let mut game = game();
        game.claim_ref = bad.map(Into::into);
        assert_eq!(b.claim(&game).await, stopped(ProofMismatch), "{bad:?}");
        assert_eq!(b.count(CLICK_JS), 0);
    }
}

#[tokio::test(start_paused = true)]
async fn an_age_page_or_a_field_is_for_the_user() {
    let terms = StoreError::Action(ActionReason::AcceptTerms);
    let age = json!({ "gate": true, "path": format!("/agecheck/app/{APP}/"), "forms": 0 });
    for changes in [age, json!({ "gate": true }), json!({ "asks": 1 })] {
        let b = bench();
        b.value(ORDER_JS, order(changes.clone()));
        assert_eq!(b.claim(&game()).await, Err(terms.clone()), "{changes}");
        assert_eq!((b.count(CLICK_JS), asked(&b)), (0, 0), "{changes}");
        assert_eq!(b.visited().len(), 1, "aucune nouvelle demande");
    }
}

#[tokio::test(start_paused = true)]
async fn blocked_pages_stop_every_operation() {
    let account = AccountId::default();
    for (state, want) in [
        (
            json!({ "captcha": true }),
            StoreError::Action(ActionReason::Captcha),
        ),
        (
            json!({ "interstitial": true }),
            StoreError::Action(ActionReason::Captcha),
        ),
        (
            json!({ "code": true }),
            StoreError::Action(ActionReason::TwoFactor),
        ),
        (
            json!({ "host": "login.steampowered.com" }),
            StoreError::Action(ActionReason::SessionExpired),
        ),
        (json!({ "status": 503 }), StoreError::Network),
        (
            json!({ "status": 403 }),
            StoreError::StoreChanged {
                what: "accès refusé par la boutique",
            },
        ),
    ] {
        let b = bench();
        b.everywhere(page("store.steampowered.com", state));
        assert_eq!(b.claim(&game()).await, Err(want.clone()));
        assert_eq!(b.shop.owns(&account, &game()).await, Err(want.clone()));
        assert_eq!(b.shop.session(&account).await, Err(want));
        assert_eq!((b.count(CLICK_JS), asked(&b)), (0, 0));
        b.assert_closed();
    }
}

#[tokio::test(start_paused = true)]
async fn a_foreign_page_is_asked_again_in_french_once() {
    let again = format!("https://store.steampowered.com/app/{APP}/?l=french");
    let german = |pages: usize| {
        let mut replies = vec![Reply::Value(json!(["de"])); 8 * pages];
        replies.push(Reply::Value(json!(["fr"])));
        replies
    };
    let b = bench();
    b.set(LANG_JS, german(1));
    assert_eq!(b.claim(&game()).await, Ok(ClaimOutcome::Clicked));
    assert_eq!(b.visited()[1], again);
    let b = bench();
    b.set(LANG_JS, german(2));
    assert!(matches!(
        b.claim(&game()).await,
        Err(StoreError::StoreChanged { .. })
    ));
    assert_eq!(b.visited()[1..], [again]);
    assert_eq!((b.count(CLICK_JS), asked(&b)), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn the_session_needs_two_signs_that_agree() {
    let account = AccountId::default();
    for (info, id, want) in [
        (json!(true), json!(true), Some(SessionStatus::Connected)),
        (
            json!(false),
            json!(false),
            Some(SessionStatus::Disconnected),
        ),
        (json!(true), json!(false), None),
        (json!(false), json!(true), None),
        (json!(null), json!(true), None),
        (json!(true), json!(null), None),
    ] {
        let b = bench();
        b.value(SESSION_JS, json!({ "info": info, "id": id }));
        let out = b.shop.session(&account).await;
        match want {
            Some(status) => assert_eq!(out, Ok(status)),
            None => assert!(matches!(out, Err(StoreError::StoreChanged { .. }))),
        }
    }
}

/// Steam rend une bibliothèque vide à un inconnu : elle ne prouve rien.
#[tokio::test(start_paused = true)]
async fn ownership_is_read_only_when_connected() {
    let account = AccountId::default();
    let b = bench();
    assert_eq!(
        b.shop.owns(&account, &game()).await,
        Ok(Ownership::NotOwned)
    );
    b.value(OWNED_JS, json!({ "status": 200, "owned": true }));
    assert_eq!(b.shop.owns(&account, &game()).await, Ok(Ownership::Owned));
    assert_eq!(b.claim(&game()).await, Ok(ClaimOutcome::AlreadyOwned));
    let seen = b.shop.inspect(&account, &game()).await;
    assert_eq!(seen, Ok(Confirmation::AlreadyOwned));
    b.value(OWNED_JS, json!({ "status": 200, "owned": null }));
    assert!(b.shop.owns(&account, &game()).await.is_err());
    b.value(OWNED_JS, json!({ "status": 200, "owned": false }));
    b.value(SESSION_JS, json!({ "info": false, "id": false }));
    let expired = StoreError::Action(ActionReason::SessionExpired);
    assert_eq!(b.shop.owns(&account, &game()).await, Err(expired.clone()));
    assert_eq!(b.claim(&game()).await, Err(expired));
    assert_eq!((b.count(CLICK_JS), asked(&b)), (0, 0));
}

/// Sans compte, le mode « me prévenir » ne contacte pas Steam.
#[tokio::test(start_paused = true)]
async fn an_account_never_used_opens_no_page() {
    let b = bench();
    b.world.lock().unwrap().unknown = true;
    let account = AccountId::default();
    assert_eq!(
        b.shop.session(&account).await,
        Ok(SessionStatus::Disconnected)
    );
    let expired = StoreError::Action(ActionReason::SessionExpired);
    assert_eq!(b.shop.owns(&account, &game()).await, Err(expired));
    assert_eq!(b.world.lock().unwrap().opened, 0);
}

#[tokio::test(start_paused = true)]
async fn a_page_that_changes_after_the_proof_is_not_clicked() {
    let b = bench();
    b.value(CLICK_JS, json!(false));
    let out = b.claim(&game()).await;
    assert!(matches!(out, Err(StoreError::StoreChanged { .. })));
    assert_eq!(b.count(CLICK_JS), 1);
    // Une réponse perdue compte comme un clic : `owns` conclura.
    let b = bench();
    b.set(CLICK_JS, [Reply::Silence]);
    assert_eq!(b.claim(&game()).await, Ok(ClaimOutcome::Clicked));
    assert_eq!(b.count(CLICK_JS), 1);
}

#[tokio::test(start_paused = true)]
async fn the_user_window_shows_the_product_and_closes() {
    let b = bench();
    b.world.lock().unwrap().user_closes = true;
    let account = AccountId::default();
    for reason in [None, Some(ActionReason::SessionExpired)] {
        let out = b.shop.open_for_user(&account, Some(&game()), reason).await;
        assert_eq!(out, Ok(()));
    }
    for ko in ["", "../cart", "4a", "042"] {
        let bad = offer(StoreId::Steam, ko);
        let out = b.shop.open_for_user(&account, Some(&bad), None).await;
        assert!(out.is_err(), "{ko}");
        assert!(b.shop.owns(&account, &bad).await.is_err(), "{ko}");
    }
    let product = format!("https://store.steampowered.com/app/{APP}/");
    let login = "https://store.steampowered.com/login/".to_owned();
    assert_eq!(b.visited(), [product, login]);
    b.assert_closed();
}

#[test]
fn cart_and_checkout_are_blocked() {
    for ko in [
        "https://store.steampowered.com/cart/",
        "https://api.steampowered.com/IAccountCartService/AddItemsToCart/v1",
        "https://checkout.steampowered.com/checkout/",
        "https://evilsteampowered.com/",
    ] {
        assert!(!SITE.allows(&Url::parse(ko).unwrap()), "{ko}");
    }
    let service = "https://api.steampowered.com/IAccountCartService/AddItemsToCart/v1";
    assert!(!SITE.allows_request(service));
    assert!(SITE.allows_request("https://store.steampowered.com/freelicense/addfreelicense/"));
}

/// Le prix ne cesse de changer : une lecture qui tombe sur zéro ne prouve rien.
#[tokio::test(start_paused = true)]
async fn a_price_that_keeps_changing_is_never_clicked() {
    let b = bench();
    let due = Reply::Value(order(json!({ "prices": ["5,99€"] })));
    let free = Reply::Value(order(json!({})));
    let mut replies = vec![];
    for _ in 0..200 {
        replies.extend([due.clone(), free.clone()]);
    }
    b.set(ORDER_JS, replies);
    let out = b.claim(&game()).await;
    assert!(
        matches!(out, Err(StoreError::StoreChanged { .. })),
        "{out:?}"
    );
    assert_eq!((b.count(CLICK_JS), asked(&b)), (0, 0));
}

/// Un disque illisible n'est pas une déconnexion.
#[tokio::test(start_paused = true)]
async fn an_unreadable_profile_is_an_error() {
    let b = bench();
    b.world.lock().unwrap().unreadable = true;
    let account = AccountId::default();
    let error = StoreError::Internal("dossier du profil illisible");
    assert_eq!(b.shop.session(&account).await, Err(error.clone()));
    assert_eq!(b.shop.owns(&account, &game()).await, Err(error));
    assert_eq!(b.world.lock().unwrap().opened, 0);
}

#[test]
fn a_blocked_address_is_logged_without_anything_private() {
    use crate::webview::place;
    for (url, want) in [
        (
            "https://checkout.steampowered.com/login/settoken?nonce=secret#x",
            "https://checkout.steampowered.com/login/settoken",
        ),
        (
            "https://steamcommunity.com/profiles/76561190000000000/edit",
            "https://steamcommunity.com/profiles/*/edit",
        ),
        (
            "https://a.test/abcdefghijklmnopqrstuvwxyzabcdefghij",
            "https://a.test/*",
        ),
        ("https://a.test/pr%C3%A9nom/x", "https://a.test/*/x"),
        ("https://nom:secret@a.test/x", "https://a.test/x"),
        ("pas une adresse", "adresse illisible"),
    ] {
        assert_eq!(place(url), want);
    }
}

/// Une réponse absente ou inconnue ne change rien : la possession conclura. Un refus affiché est dit.
/// Dans tous les cas, un seul clic.
#[tokio::test(start_paused = true)]
async fn only_a_refusal_on_the_answer_page_is_reported() {
    let clicked = || Ok(ClaimOutcome::Clicked);
    let refused = || Err(StoreError::Action(ActionReason::StoreRefused));
    let captcha = page("store.steampowered.com", json!({ "captcha": true }));
    let null = || Reply::Value(json!(null));
    let elsewhere = edit(answer(true), json!({ "added": false }));
    for (name, replies, want) in [
        ("muette", vec![Reply::Silence], clicked()),
        ("illisible", vec![null()], clicked()),
        ("sans refus", vec![Reply::Value(answer(false))], clicked()),
        (
            "refus sur une autre page",
            vec![Reply::Value(elsewhere)],
            clicked(),
        ),
        ("refus", vec![Reply::Value(answer(true))], refused()),
        (
            "refus tardif",
            vec![null(), Reply::Value(answer(true))],
            refused(),
        ),
        (
            "captcha",
            vec![captcha],
            Err(StoreError::Action(ActionReason::Captcha)),
        ),
    ] {
        let b = bench();
        b.set(ANSWER_JS, replies);
        assert_eq!(b.claim(&game()).await, want, "{name}");
        assert_eq!((b.count(CLICK_JS), asked(&b)), (1, 1), "{name}");
        assert!(b.count(ANSWER_JS) <= 10, "{name}");
    }
}
