use super::*;
use crate::gog::*;

const ID: &str = "1207659803";

fn announced(changes: Value) -> Value {
    let mut v = json!({
        "status": 200, "count": 1, "id": ID, "title": "Memoria", "slug": "memoria",
        "end": later().to_rfc3339(),
    });
    for (key, value) in changes.as_object().unwrap() {
        v[key] = value.clone();
    }
    v
}

fn banner(changes: Value) -> Value {
    let mut v = json!({
        "langs": ["en"], "sections": 1, "buttons": ["Add to library"],
        "header": ["Giveaway: Claim Memoria and don't miss the best GOG offers!"],
        "link": ["https://www.gog.com/en/game/memoria"], "payment": false,
    });
    for (key, value) in changes.as_object().unwrap() {
        v[key] = value.clone();
    }
    v
}

fn toggles(states: [bool; 3]) -> Value {
    let keys = ["aaaaaaaa", "bbbbbbbb", "cccccccc"];
    keys.iter()
        .zip(states)
        .map(|(key, enabled)| json!({ "key": key, "enabled": enabled }))
        .collect()
}

fn memoria() -> Offer {
    offer(StoreId::Gog, ID)
}

/// Tout concorde : le clic est permis.
fn bench() -> Bench<Gog> {
    let b = Bench::new(Gog);
    b.value(SESSION_JS, json!({ "status": 200, "logged": true }));
    b.value(OWNED_JS, json!({ "status": 200, "owned": false }));
    b.value(ANNOUNCED_JS, announced(json!({})));
    b.value(LANG_JS, json!(["en"]));
    b.value(BANNER_JS, banner(json!({})));
    b.value(TOGGLES_JS, toggles([true, false, false]));
    b.value(CLICK_JS, json!(true));
    b.value(UNTICK_JS, json!(true));
    b.value("giveawayClaimingError", json!(true));
    *b.guard.offer.lock().unwrap() = Some(memoria());
    b
}

fn stopped(reason: FailureReason) -> Result<ClaimOutcome, StoreError> {
    Ok(ClaimOutcome::Stopped(Refusal::NotFree(reason)))
}

fn changed(out: Result<ClaimOutcome, StoreError>) -> bool {
    matches!(out, Err(StoreError::StoreChanged { .. }))
}

#[tokio::test(start_paused = true)]
async fn a_concordant_giveaway_is_clicked_once_after_saving_the_toggles() {
    let b = bench();
    assert_eq!(b.claim(&memoria()).await, Ok(ClaimOutcome::Clicked));
    assert_eq!(b.count(CLICK_JS), 1);
    let recovery = b.guard.recovery.lock().unwrap();
    assert_eq!(recovery.len(), 1);
    assert_eq!(
        serde_json::to_value(&recovery[0].toggles).unwrap(),
        toggles([true, false, false])
    );
    // Le clic revérifie exactement le bandeau qui a servi de preuve.
    let evals = &b.world.lock().unwrap().evals;
    let click = evals.iter().find(|js| js.contains(CLICK_JS)).unwrap();
    assert!(click.contains(r#""link":["https://www.gog.com/en/game/memoria"]"#));
}

#[tokio::test(start_paused = true)]
async fn the_dry_run_goes_to_the_button_and_never_clicks() {
    let mut b = bench();
    b.guard.dry_run = true;
    let out = b.claim(&memoria()).await;
    assert_eq!(out, Ok(ClaimOutcome::Stopped(Refusal::DryRun)));
    assert_eq!(b.guard.proofs.lock().unwrap().len(), 1);
    assert_eq!(b.count(CLICK_JS), 0);
}

#[tokio::test(start_paused = true)]
async fn without_a_saved_recovery_the_guard_is_not_even_asked() {
    let mut b = bench();
    b.guard.refuse_recovery = true;
    let out = b.claim(&memoria()).await;
    assert_eq!(out, Ok(ClaimOutcome::Stopped(Refusal::NotRecorded)));
    assert!(b.guard.proofs.lock().unwrap().is_empty());
    assert_eq!(b.count(CLICK_JS), 0);
}

/// GOG n'affiche pas de total : un lien de paiement dans le bandeau en tient lieu.
#[tokio::test(start_paused = true)]
async fn anything_but_the_announced_giveaway_is_refused() {
    let mismatch = FailureReason::ProofMismatch;
    let past = (Utc::now() - TimeDelta::minutes(1)).to_rfc3339();
    let other = "Giveaway: Claim Autre and don't miss the best GOG offers!";
    let cases = [
        ("payant", json!({}), json!({ "payment": true }), mismatch),
        (
            "mauvais jeu annoncé",
            json!({ "id": "7" }),
            json!({}),
            mismatch,
        ),
        (
            "mauvais jeu affiché",
            json!({}),
            json!({ "header": [other], "link": ["https://www.gog.com/en/game/autre"] }),
            mismatch,
        ),
        (
            "mauvais lien",
            json!({}),
            json!({ "link": ["https://www.gog.com/en/game/autre"] }),
            mismatch,
        ),
        ("deux cadeaux", json!({ "count": 2 }), json!({}), mismatch),
        (
            "expirée",
            json!({ "end": past }),
            json!({}),
            FailureReason::Unavailable,
        ),
        (
            "aucun cadeau",
            json!({ "count": 0 }),
            json!({}),
            FailureReason::Unavailable,
        ),
    ];
    for (name, api, page, reason) in cases {
        let b = bench();
        b.value(ANNOUNCED_JS, announced(api));
        b.value(BANNER_JS, banner(page));
        assert_eq!(b.claim(&memoria()).await, stopped(reason), "{name}");
        assert_eq!(b.count(CLICK_JS), 0, "{name}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_changed_or_unreadable_page_stops_before_the_guard() {
    let link = "https://www.gog.com/en/game/memoria";
    for page in [
        json!({ "buttons": [] }),
        json!({ "buttons": ["Buy now"] }),
        json!({ "buttons": ["Add to library", "Add to library"] }),
        json!({ "sections": 0 }),
        json!({ "header": ["Memoria"] }),
        json!({ "header": [] }),
        json!({ "link": [link, link] }),
        json!({ "link": ["https://evil.test/en/game/memoria"] }),
    ] {
        let b = bench();
        b.value(BANNER_JS, banner(page.clone()));
        assert!(changed(b.claim(&memoria()).await), "{page}");
        assert!(b.guard.proofs.lock().unwrap().is_empty(), "{page}");
        assert_eq!(b.count(CLICK_JS), 0, "{page}");
    }
    for api in [
        json!({ "count": null }),
        json!({ "id": null }),
        json!({ "end": "demain" }),
        json!({ "status": 404 }),
    ] {
        let b = bench();
        b.value(ANNOUNCED_JS, announced(api.clone()));
        assert!(changed(b.claim(&memoria()).await), "{api}");
        assert_eq!(b.count(CLICK_JS), 0, "{api}");
    }
    // Sans l'état des abonnements, impossible de les rétablir ensuite.
    let b = bench();
    b.value(TOGGLES_JS, json!([]));
    assert!(changed(b.claim(&memoria()).await));
    assert_eq!(b.count(CLICK_JS), 0);
}

#[tokio::test(start_paused = true)]
async fn a_page_that_changes_after_the_proof_is_not_clicked_twice() {
    let b = bench();
    b.value(CLICK_JS, json!(false));
    assert!(changed(b.claim(&memoria()).await));
    assert_eq!(b.count(CLICK_JS), 1);
}

#[tokio::test(start_paused = true)]
async fn a_lost_answer_counts_as_a_click() {
    let b = bench();
    b.set(CLICK_JS, [Reply::Silence]);
    assert_eq!(b.claim(&memoria()).await, Ok(ClaimOutcome::Clicked));
    assert_eq!(b.count(CLICK_JS), 1);
}

#[tokio::test(start_paused = true)]
async fn a_captcha_after_the_click_is_reported() {
    let b = bench();
    b.set(
        "giveawayClaimingError",
        [page("www.gog.com", json!({ "captcha": true }))],
    );
    let captcha = Err(StoreError::Action(ActionReason::Captcha));
    assert_eq!(b.claim(&memoria()).await, captcha);
    assert_eq!(b.count(CLICK_JS), 1);
}

#[tokio::test(start_paused = true)]
async fn an_owned_game_is_left_alone() {
    let b = bench();
    b.value(OWNED_JS, json!({ "status": 200, "owned": true }));
    assert_eq!(b.claim(&memoria()).await, Ok(ClaimOutcome::AlreadyOwned));
    let account = AccountId::default();
    let owned = b.shop.owns(&account, &memoria()).await;
    assert_eq!(owned, Ok(Ownership::Owned));
    let seen = b.shop.inspect(&account, &memoria()).await;
    assert_eq!(seen, Ok(Confirmation::AlreadyOwned));
    assert_eq!(b.count(CLICK_JS), 0);
    b.assert_closed();
}

/// Chaque état de page, pour chaque opération.
#[tokio::test(start_paused = true)]
async fn blocked_pages_stop_every_operation() {
    let action = StoreError::Action;
    let cases = [
        (
            page("www.gog.com", json!({ "captcha": true })),
            action(ActionReason::Captcha),
        ),
        (
            page("www.gog.com", json!({ "interstitial": true })),
            action(ActionReason::Captcha),
        ),
        (
            page("www.gog.com", json!({ "code": true })),
            action(ActionReason::TwoFactor),
        ),
        (
            page("login.gog.com", json!({})),
            action(ActionReason::SessionExpired),
        ),
        (
            page("chromewebdata", json!({ "protocol": "chrome-error:" })),
            StoreError::Network,
        ),
        (
            page("www.gog.com", json!({ "status": 503 })),
            StoreError::Network,
        ),
        (Reply::Offline, StoreError::Network),
        (Reply::Silence, StoreError::Network),
    ];
    let account = AccountId::default();
    let data = RecoveryData {
        toggles: serde_json::from_value(toggles([true, false, false])).unwrap(),
    };
    for (reply, error) in cases {
        let b = bench();
        b.everywhere(reply);
        assert_eq!(b.claim(&memoria()).await, Err(error.clone()));
        assert_eq!(b.shop.session(&account).await, Err(error.clone()));
        let owned = b.shop.owns(&account, &memoria()).await;
        assert_eq!(owned, Err(error.clone()));
        let seen = b.shop.inspect(&account, &memoria()).await;
        assert_eq!(seen, Err(error.clone()));
        assert_eq!(b.shop.settle(&account, &data).await, Err(error));
        assert_eq!(b.count(CLICK_JS), 0);
        b.assert_closed();
    }
}

#[tokio::test(start_paused = true)]
async fn disconnected_is_never_a_guess() {
    let account = AccountId::default();
    let b = bench();
    b.value(SESSION_JS, json!({ "status": 200, "logged": false }));
    let out = b.shop.session(&account).await;
    assert_eq!(out, Ok(SessionStatus::Disconnected));
    let expired = Err(StoreError::Action(ActionReason::SessionExpired));
    assert_eq!(b.claim(&memoria()).await, expired);

    for unreadable in [
        json!({ "status": 200, "logged": null }),
        json!({ "status": 404, "logged": null }),
        json!({}),
    ] {
        b.value(SESSION_JS, unreadable);
        let out = b.shop.session(&account).await;
        assert!(matches!(out, Err(StoreError::StoreChanged { .. })));
    }
    b.assert_closed();
}

#[tokio::test(start_paused = true)]
async fn inspect_confirms_only_the_current_giveaway() {
    let account = AccountId::default();
    let b = bench();
    let wanted = memoria();
    let out = b.shop.inspect(&account, &wanted).await;
    assert_eq!(out, Ok(Confirmation::Confirmed(Box::new(wanted))));
    let out = b.shop.inspect(&account, &offer(StoreId::Gog, "7")).await;
    let mismatch = Confirmation::Rejected(FailureReason::ProofMismatch);
    assert_eq!(out, Ok(mismatch));
}

#[tokio::test(start_paused = true)]
async fn settle_unticks_what_the_claim_ticked_then_reads_again() {
    let account = AccountId::default();
    let before = |states| RecoveryData {
        toggles: serde_json::from_value(toggles(states)).unwrap(),
    };
    let marketing = Err(StoreError::Action(ActionReason::MarketingOptOut));
    let now = |states| Reply::Value(toggles(states));

    let b = bench();
    let (dirty, clean) = ([true, true, false], [true, false, false]);
    b.set(TOGGLES_JS, [now(dirty), now(dirty), now(clean)]);
    assert_eq!(b.shop.settle(&account, &before(clean)).await, Ok(()));
    assert_eq!(b.count(UNTICK_JS), 1);
    {
        let evals = &b.world.lock().unwrap().evals;
        let untick = evals.iter().find(|js| js.contains(UNTICK_JS)).unwrap();
        assert!(untick.contains(r#"{"key":"bbbbbbbb"}"#));
    }
    // Rejoué : rien à faire, donc aucun geste.
    assert_eq!(b.shop.settle(&account, &before(clean)).await, Ok(()));
    assert_eq!(b.count(UNTICK_JS), 1);

    // GOG n'a pas enregistré le retrait.
    let b = bench();
    b.set(TOGGLES_JS, [now(dirty)]);
    assert_eq!(b.shop.settle(&account, &before(clean)).await, marketing);

    // Le rechargement échoue : la page déjà décochée ne prouve rien.
    let b = bench();
    b.world.lock().unwrap().stuck = true;
    b.set(TOGGLES_JS, [now(dirty), now(dirty), now(clean)]);
    let out = b.shop.settle(&account, &before(clean)).await;
    assert_eq!(out, Err(StoreError::Network));

    // Case disparue ou introuvable.
    let b = bench();
    b.value(TOGGLES_JS, json!([{ "key": "aaaaaaaa", "enabled": true }]));
    assert_eq!(b.shop.settle(&account, &before(clean)).await, marketing);
    let b = bench();
    b.set(TOGGLES_JS, [now(dirty)]);
    b.value(UNTICK_JS, json!(false));
    assert_eq!(b.shop.settle(&account, &before(clean)).await, marketing);
    b.assert_closed();

    // Rien relevé avant l'ajout : aucune page ouverte.
    let b = bench();
    let nothing = RecoveryData::default();
    assert_eq!(b.shop.settle(&account, &nothing).await, Ok(()));
    assert_eq!(b.world.lock().unwrap().opened, 0);
}

#[tokio::test(start_paused = true)]
async fn the_giveaway_is_only_read_in_english() {
    const LANGUAGE: Result<ClaimOutcome, StoreError> = Err(StoreError::StoreChanged {
        what: "langue de la page GOG, anglais attendu",
    });
    const HOME: &str = "https://www.gog.com/en/";
    // Une page étrangère est relue huit fois avant d'être jugée.
    let foreign = |pages: usize| {
        let mut replies = vec![Reply::Value(json!(["de"])); 8 * pages];
        replies.push(Reply::Value(json!(["en-US"])));
        replies
    };
    let b = bench();
    b.set(LANG_JS, foreign(1));
    assert_eq!(b.claim(&memoria()).await, Ok(ClaimOutcome::Clicked));
    assert_eq!(b.visited()[1..], [HOME, HOME]);

    // Une seconde page étrangère arrête tout.
    let b = bench();
    b.set(LANG_JS, foreign(2));
    assert_eq!(b.claim(&memoria()).await, LANGUAGE);
    assert_eq!(b.visited()[1..], [HOME, HOME]);
    assert_eq!(b.count(BANNER_JS) + b.count(CLICK_JS), 0);
    assert!(b.guard.proofs.lock().unwrap().is_empty());

    // La page a changé de langue entre la vérification et le relevé.
    let b = bench();
    b.value(BANNER_JS, banner(json!({ "langs": ["de"] })));
    assert_eq!(b.claim(&memoria()).await, LANGUAGE);
    assert_eq!(b.count(CLICK_JS), 0);
    assert!(b.guard.proofs.lock().unwrap().is_empty());
}

/// Décoché, mais la réponse s'est perdue : la relecture tranche, dans les deux sens.
#[tokio::test(start_paused = true)]
async fn an_untick_without_an_answer_is_settled_by_reading_again() {
    let data = RecoveryData {
        toggles: serde_json::from_value(toggles([true, false, false])).unwrap(),
    };
    let account = AccountId::default();
    for (after, done) in [([true, false, false], true), ([true, true, false], false)] {
        let b = bench();
        let ticked = Reply::Value(toggles([true, true, false]));
        // Deux relevés identiques avant le geste, puis ceux d'après.
        let replies = [ticked.clone(), ticked, Reply::Value(toggles(after))];
        b.set(TOGGLES_JS, replies);
        b.set(UNTICK_JS, [Reply::Silence]);
        let out = b.shop.settle(&account, &data).await;
        assert_eq!(out.is_ok(), done, "{after:?} {out:?}");
        assert_eq!(b.count(UNTICK_JS), 1);
    }
}
