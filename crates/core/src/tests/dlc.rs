//! DLC de Steam, et Steam en mode automatique : mêmes garanties que les autres boutiques.

use super::bench::*;
use crate::Clock;
use chrono::TimeDelta;
use razzia_contracts::{api::*, offer::*, proof::FreeProof, store::*};
use razzia_fakes::{Call, scenario::dlc};
use std::time::Duration;

/// DLC Steam en cours pendant dix jours.
fn world() -> (World, Offer) {
    let world = World::new();
    let offer = Offer {
        ends_at: Some(world.clock.now() + TimeDelta::days(10)),
        ..dlc("4242")
    };
    world.publish([offer.clone()]);
    (world, offer)
}

/// Réponses du connecteur Steam quand l'utilisateur n'est pas connecté.
fn without_account(world: &World) {
    world.steam.fake.edit(|s| {
        s.session = Ok(SessionStatus::Disconnected);
        s.owns_error = Some(StoreError::Action(ActionReason::SessionExpired));
    });
}

fn auto(s: &mut Settings) {
    s.include_dlc = true;
    s.modes.steam = StoreMode::Auto;
}

impl Bench {
    fn known(&self, offer: &Offer) -> bool {
        self.engine.db.offer(&offer.id).unwrap().is_some()
    }

    async fn save(&self, edit: impl FnOnce(&mut Settings)) {
        self.engine.save_settings(settings(edit)).await.unwrap();
    }
}

/// Le parcours réel : détecté, annoncé une fois, ouvert dans Steam, déclaré, puis fini.
#[tokio::test(start_paused = true)]
async fn a_steam_dlc_from_discovery_to_the_end() {
    let (world, offer) = world();
    without_account(&world);
    *world.shell.clients.lock().unwrap() = vec![(StoreId::Steam, true)];
    let b = world.start_with(|s| s.include_dlc = true);
    b.first_check().await;
    b.next_check().await;
    let told = Notice::Available {
        offers: vec![(StoreId::Steam, offer.kind, offer.title.clone())],
    };
    assert_eq!(b.shell.notices(), [told]);
    let shown = b.snapshot().await.current;
    assert_eq!(shown.len(), 1);
    assert_eq!(
        (shown[0].kind, shown[0].state),
        (OfferKind::Dlc, OfferState::Confirmed)
    );
    assert_eq!(shown[0].base_game, offer.base_game);

    b.engine.open_offer(offer.id.clone()).await.unwrap();
    assert_eq!(*b.shell.shown.lock().unwrap(), ["4242"]);
    assert_eq!(b.steam.count(Call::OpenForUser), 0);
    assert_eq!(b.state(&offer), state(OfferState::Confirmed));

    b.engine.mark_owned(offer.id.clone()).await.unwrap();
    assert_eq!(
        b.snapshot().await.current[0].state,
        OfferState::AlreadyOwned
    );
    b.next_check().await;
    b.publish([]);
    minutes(10 * 24 * 60).await;
    let end = b.snapshot().await;
    assert!(end.current.is_empty() && end.upcoming.is_empty());
    assert_eq!(b.state(&offer), state(OfferState::AlreadyOwned));
    let history = b.engine.get_history().await.unwrap().items;
    assert_eq!((history.len(), history[0].declared), (1, true));
    assert_eq!(history[0].base_game, offer.base_game);
    assert_eq!(b.shell.notices().len(), 1);
    assert_eq!(b.steam.count(Call::Claim), 0);
}

#[tokio::test(start_paused = true)]
async fn a_dlc_left_aside_simply_ends() {
    let (world, offer) = world();
    without_account(&world);
    let b = world.start_with(|s| s.include_dlc = true);
    b.first_check().await;
    b.publish([]);
    minutes(11 * 24 * 60).await;
    assert_eq!(b.state(&offer), state(OfferState::Expired));
    assert!(b.snapshot().await.current.is_empty());
}

#[tokio::test(start_paused = true)]
async fn without_the_setting_a_dlc_does_not_exist() {
    let (world, offer) = world();
    let later = Offer {
        id: OfferId::new(StoreId::Steam, "43"),
        product_ref: "43".into(),
        starts_at: Some(world.clock.now() + TimeDelta::days(2)),
        ..offer.clone()
    };
    world.publish([offer.clone(), later]);
    let b = world.start_with(|s| s.modes.steam = StoreMode::Auto);
    b.first_check().await;
    b.next_check().await;
    let snapshot = b.snapshot().await;
    assert!(snapshot.current.is_empty() && snapshot.upcoming.is_empty());
    assert!(!b.known(&offer));
    assert_eq!(b.shell.notices(), []);
    assert_eq!(b.steam.fake.calls(), []);
    assert!(b.discovery.inner.details_asked.lock().unwrap().is_empty());

    // L'activer relance aussitôt un contrôle.
    let searches = b.searches();
    b.save(|s| {
        s.include_dlc = true;
        s.modes.steam = StoreMode::Auto;
    })
    .await;
    minutes(1).await;
    assert_eq!(b.searches(), searches + 1);
    let snapshot = b.snapshot().await;
    assert_eq!((snapshot.current.len(), snapshot.upcoming.len()), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn turning_the_setting_off_hides_dlc_but_keeps_the_history() {
    let (world, owned) = world();
    let b = world.start_with(auto);
    b.first_check().await;
    assert_eq!(b.acquired().await, std::slice::from_ref(&owned.id));
    let left = Offer {
        id: OfferId::new(StoreId::Steam, "43"),
        product_ref: "43".into(),
        ..owned.clone()
    };
    b.publish([owned.clone(), left.clone()]);
    b.save(|s| s.include_dlc = true).await;
    b.next_check().await;
    assert_eq!(b.snapshot().await.current.len(), 2);

    b.save(|_| ()).await;
    let (notices, calls) = (b.shell.notices(), b.steam.fake.calls());
    assert!(b.snapshot().await.current.is_empty());
    let history = b.engine.get_history().await.unwrap().items;
    assert_eq!((history.len(), history[0].kind), (1, OfferKind::Dlc));
    assert_eq!(history[0].base_game, owned.base_game);
    b.next_check().await;
    assert_eq!((b.shell.notices(), b.steam.fake.calls()), (notices, calls));

    // Toujours là si l'utilisateur change d'avis, et fini à sa date sinon.
    b.save(|s| s.include_dlc = true).await;
    assert_eq!(b.snapshot().await.current.len(), 2);
    b.save(|_| ()).await;
    minutes(11 * 24 * 60).await;
    assert_eq!(b.state(&left), state(OfferState::Expired));
}

/// Un ajout automatique demande les deux réglages.
#[tokio::test(start_paused = true)]
async fn a_dlc_is_claimed_only_with_both_settings() {
    for (include, mode, clicks) in [
        (false, StoreMode::Auto, 0),
        (true, StoreMode::Notify, 0),
        (true, StoreMode::Off, 0),
        (true, StoreMode::Auto, 1),
    ] {
        let (world, offer) = world();
        let b = world.start_with(|s| (s.include_dlc, s.modes.steam) = (include, mode));
        b.first_check().await;
        b.next_check().await;
        assert_eq!(b.steam.count(Call::Claim), clicks, "{include} {mode:?}");
        assert_eq!(b.clicks(), clicks);
        if clicks == 1 {
            assert_eq!(b.state(&offer), state(OfferState::Acquired));
            let items = vec![(offer.kind, offer.title.clone())];
            assert_eq!(b.shell.notices(), [Notice::Acquired { items }]);
        }
    }
}

/// Le garde relit le réglage juste avant le clic.
#[test]
fn turning_the_setting_off_during_a_claim_stops_the_click() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_time()
        .build()
        .unwrap();
    runtime.block_on(async {
        let (world, offer) = world();
        let engine = world.engine({
            let db = crate::Db::open_in_memory().unwrap();
            db.save_settings(&settings(auto)).unwrap();
            db
        });
        assert!(engine.may_claim(&offer));
        engine
            .save_settings(settings(|s| s.modes.steam = StoreMode::Auto))
            .await
            .unwrap();
        assert!(!engine.may_claim(&offer));
        let game = Offer {
            kind: OfferKind::Game,
            base_game: None,
            ..offer.clone()
        };
        assert!(engine.may_claim(&game));
        let mystery = Offer {
            kind: OfferKind::Mystery,
            ..game
        };
        assert!(!engine.may_claim(&mystery));
    });
}

#[tokio::test(start_paused = true)]
async fn epic_and_gog_never_get_a_dlc() {
    for store in [StoreId::Epic, StoreId::Gog] {
        let world = World::new();
        let game = world.offer(store, "7");
        let dlc = Offer {
            kind: OfferKind::Dlc,
            ..game.clone()
        };
        // Il n'empêche pas les autres offres d'être traitées.
        let next = world.offer(store, "8");
        world.publish([dlc.clone(), next.clone()]);
        let b = world
            .start_with(|s| (s.modes.epic, s.modes.gog) = (StoreMode::Notify, StoreMode::Notify));
        b.first_check().await;
        assert!(!b.known(&dlc));
        assert_eq!(b.state(&next), state(OfferState::Confirmed));
        b.save(auto).await;
        // Annoncé comme un jeu, puis démenti par la boutique.
        b.publish([game.clone()]);
        *b.discovery.inner.confirmation.lock().unwrap() =
            Some(Ok(Confirmation::Confirmed(Box::new(dlc.clone()))));
        b.next_check().await;
        assert_eq!(b.state(&game), failed(FailureReason::StoreChanged));
        assert_eq!(b.stores().map(|s| s.count(Call::Claim)), [0; 3]);
        // Déjà connu comme un jeu, puis annoncé comme un DLC : ignoré, sans gêner les autres.
        let last = b.offer(store, "9");
        b.publish([dlc.clone(), last.clone()]);
        *b.discovery.inner.confirmation.lock().unwrap() = None;
        b.save(|s| (s.modes.epic, s.modes.gog) = (StoreMode::Notify, StoreMode::Notify))
            .await;
        b.next_check().await;
        assert_eq!(b.state(&last), state(OfferState::Confirmed));
    }
}

/// Une source hésitante ne transforme pas un DLC en jeu.
#[tokio::test(start_paused = true)]
async fn a_dlc_stays_a_dlc() {
    let (world, dlc) = world();
    let b = world.start_with(|s| s.include_dlc = true);
    b.first_check().await;
    let game = Offer {
        kind: OfferKind::Game,
        base_game: None,
        ..dlc.clone()
    };
    b.publish([game]);
    b.save(|s| s.modes.steam = StoreMode::Auto).await;
    b.next_check().await;
    let stored = b.engine.db.offer(&dlc.id).unwrap().unwrap().offer;
    assert_eq!(
        (stored.kind, stored.base_game),
        (OfferKind::Dlc, dlc.base_game)
    );
    assert_eq!(b.steam.count(Call::Claim), 0);
}

// --- Steam en mode automatique ---

fn steam_game(world: &World) -> Offer {
    let offer = world.offer(StoreId::Steam, "42");
    world.publish([offer.clone()]);
    offer
}

#[tokio::test(start_paused = true)]
async fn steam_stays_by_hand_by_default() {
    assert_eq!(Settings::default().modes.steam, StoreMode::Notify);
    let world = World::new();
    let offer = steam_game(&world);
    let b = world.start();
    b.first_check().await;
    assert_eq!(b.state(&offer), state(OfferState::Confirmed));
    assert_eq!(b.clicks(), 0);
}

#[tokio::test(start_paused = true)]
async fn steam_in_auto_needs_a_real_proof() {
    for (raw, clicks, expected) in [
        ("0,00 €", 1, state(OfferState::Acquired)),
        ("4,99 €", 0, failed(FailureReason::TotalNotZero)),
        ("Gratuit", 0, failed(FailureReason::TotalUnreadable)),
    ] {
        for dlc in [false, true] {
            let (world, extra) = world();
            let offer = if dlc { extra } else { steam_game(&world) };
            let proof = FreeProof::Total {
                raw: Some(raw.into()),
            };
            world.steam.fake.edit(|s| s.proof = proof);
            let b = world.start_with(auto);
            b.first_check().await;
            assert_eq!(
                (b.clicks(), b.state(&offer)),
                (clicks, expected),
                "{raw} {dlc}"
            );
        }
    }
}

#[tokio::test(start_paused = true)]
async fn an_uncertain_steam_click_is_never_repeated() {
    let (world, offer) = world();
    world.steam.fake.edit(|s| {
        s.click_grants = false;
        s.after_click = Some(StoreError::Network);
    });
    let b = world.start_with(auto);
    b.first_check().await;
    assert_eq!(b.state(&offer), action(ActionReason::CheckPossession));
    b.engine.check_now().await.unwrap();
    b.next_check().await;
    assert_eq!(b.clicks(), 1);
    let asked = Notice::Action {
        store: StoreId::Steam,
        item: Some((OfferKind::Dlc, offer.title.clone())),
        reason: ActionReason::CheckPossession,
    };
    assert_eq!(b.shell.notices(), [asked]);
    // Caché, mais suivi jusqu'à sa preuve, et toujours sans second clic.
    b.save(|s| s.modes.steam = StoreMode::Auto).await;
    b.steam.fake.edit(|s| {
        s.owned.insert("4242".into());
    });
    b.next_check().await;
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
    assert_eq!(b.clicks(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_steam_control_or_expired_session_asks_the_user_in_our_window() {
    // Captcha ou contrôle avant le clic.
    let world = World::new();
    let offer = steam_game(&world);
    *world.shell.clients.lock().unwrap() = vec![(StoreId::Steam, true)];
    world
        .steam
        .fake
        .edit(|s| s.before_click = Some(StoreError::Action(ActionReason::Captcha)));
    let b = world.start_with(auto);
    b.first_check().await;
    assert_eq!(b.state(&offer), action(ActionReason::Captcha));
    b.engine.open_offer(offer.id.clone()).await.unwrap();
    assert_eq!(b.steam.count(Call::OpenForUser), 1);
    assert!(b.shell.shown.lock().unwrap().is_empty());
    assert_eq!(b.clicks(), 0);

    // Session perdue après une connexion.
    let world = World::new();
    let offer = steam_game(&world);
    let b = world.start_with(auto);
    b.engine.login(StoreId::Steam).await.unwrap();
    without_account(&b.world);
    b.first_check().await;
    assert_eq!(b.state(&offer), action(ActionReason::SessionExpired));
    assert_eq!(b.snapshot().await.accounts[2].state, AccountState::Expired);
    // Connecté et automatique : « Je l'ai ajouté » ne remplace pas la preuve.
    b.steam.fake.edit(|s| s.owns_error = None);
    b.engine.login(StoreId::Steam).await.unwrap();
    let declared = b.engine.mark_owned(offer.id.clone()).await;
    assert_eq!(declared, Err(ApiError::Internal));
    minutes(8).await;
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
}

#[tokio::test(start_paused = true)]
async fn an_auto_steam_never_connected_only_announces() {
    let world = World::new();
    let offer = steam_game(&world);
    without_account(&world);
    let b = world.start_with(auto);
    b.first_check().await;
    let offers = vec![(StoreId::Steam, offer.kind, offer.title.clone())];
    assert_eq!(b.shell.notices(), [Notice::Available { offers }]);
    b.engine.mark_owned(offer.id.clone()).await.unwrap();
    assert_eq!(b.state(&offer), state(OfferState::AlreadyOwned));
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(b.steam.count(Call::Claim), 0);
}

#[test]
fn older_settings_leave_dlc_out() {
    let mut old = serde_json::to_value(settings(|_| ())).unwrap();
    old.as_object_mut().unwrap().remove("include_dlc").unwrap();
    let old: Settings = serde_json::from_value(old).unwrap();
    assert!(!old.include_dlc);
}

/// Steam affiche un refus après le clic : une seule relecture, puis le motif exact. Jamais de second
/// clic, et une possession prouvée l'emporte, tout de suite comme plus tard.
#[tokio::test(start_paused = true)]
async fn a_refusal_shown_by_steam_is_told_at_once() {
    for grants in [false, true] {
        let (world, offer) = world();
        world.steam.fake.edit(|s| {
            s.click_grants = grants;
            s.after_click = Some(StoreError::Action(ActionReason::StoreRefused));
        });
        let b = world.start_with(auto);
        // Bien avant les cinq minutes de relectures d'un clic sans réponse.
        tokio::time::sleep(Duration::from_secs(45)).await;
        assert_eq!(b.clicks(), 1);
        if grants {
            assert_eq!(b.state(&offer), state(OfferState::Acquired));
            continue;
        }
        let refused = action(ActionReason::StoreRefused);
        assert_eq!(b.state(&offer), refused);
        // Avant l'ajout, puis une fois après.
        assert_eq!(b.steam.count(Call::Owns), 2);
        assert_eq!(b.shell.notices().len(), 1);

        b.engine.check_now().await.unwrap();
        b.next_check().await;
        assert_eq!((b.state(&offer), b.clicks()), (refused, 1));
        assert_eq!(b.shell.notices().len(), 1);
        b.steam.fake.edit(|s| {
            s.owned.insert("4242".into());
        });
        b.next_check().await;
        assert_eq!(b.state(&offer), state(OfferState::Acquired));
        assert_eq!(b.clicks(), 1);
    }
}
