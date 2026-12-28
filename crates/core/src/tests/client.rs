//! Ouverture dans le logiciel de la boutique : pour regarder un jeu, jamais pour le terminer.

use super::bench::*;
use crate::Clock;
use chrono::TimeDelta;
use razzia_contracts::{api::*, offer::*};
use razzia_fakes::Call;

fn install(world: &World, answer: bool) {
    *world.shell.clients.lock().unwrap() = StoreId::ALL.map(|s| (s, answer)).into();
}

impl Bench {
    /// Rend ce que le logiciel a montré, puis le nombre de fenêtres de razzia.
    async fn visit(&self, offer: &Offer) -> (Vec<String>, usize) {
        let windows = || -> usize {
            self.stores()
                .iter()
                .map(|s| s.count(Call::OpenForUser))
                .sum()
        };
        let before = windows();
        self.engine.open_offer(offer.id.clone()).await.unwrap();
        let shown = std::mem::take(&mut *self.shell.shown.lock().unwrap());
        (shown, windows() - before)
    }
}

/// Acquis chez Epic, déjà possédé chez GOG, à venir chez Epic, annoncé chez Steam.
fn world() -> (World, [Offer; 4]) {
    let world = World::new();
    let later = Offer {
        starts_at: Some(world.clock.now() + TimeDelta::days(5)),
        ..world.offer(StoreId::Epic, "bientot")
    };
    let offers = [
        world.offer(StoreId::Epic, "acquis"),
        world.offer(StoreId::Gog, "7"),
        later,
        world.offer(StoreId::Steam, "42"),
    ];
    world.gog.fake.edit(|s| {
        s.owned.insert("7".into());
    });
    world.publish(offers.clone());
    (world, offers)
}

#[tokio::test(start_paused = true)]
async fn a_game_to_look_at_opens_in_the_client() {
    let (world, offers) = world();
    install(&world, true);
    let b = world.start();
    b.first_check().await;
    assert_eq!(b.state(&offers[0]), state(OfferState::Acquired));
    assert_eq!(b.state(&offers[1]), state(OfferState::AlreadyOwned));
    assert_eq!(b.state(&offers[3]), state(OfferState::Confirmed));
    assert_eq!(b.snapshot().await.clients, StoreId::ALL);
    // Même hors ligne : c'est le logiciel qui le dira.
    b.engine.signal(SystemSignal::NetworkDown).await;
    for offer in &offers {
        let expected = (vec![offer.product_ref.clone()], 0);
        assert_eq!(b.visit(offer).await, expected, "{}", offer.id);
    }
}

#[tokio::test(start_paused = true)]
async fn the_web_page_replaces_a_missing_or_failing_client() {
    for (installed, answer, open_in) in [
        (false, false, OpenIn::Client),
        (true, false, OpenIn::Client),
        (true, true, OpenIn::Web),
    ] {
        let (world, offers) = world();
        if installed {
            install(&world, answer);
        }
        let b = world.start_with(|s| s.open_in = open_in);
        b.first_check().await;
        let asked = installed && open_in == OpenIn::Client;
        for offer in &offers {
            let shown = vec![offer.product_ref.clone(); usize::from(asked)];
            assert_eq!(b.visit(offer).await, (shown, 1), "{}", offer.id);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn an_epic_or_gog_offer_to_finish_stays_in_our_window() {
    for store in [StoreId::Epic, StoreId::Gog] {
        for next in ["action", "échec", "à ajouter", "marketing"] {
            let world = World::new();
            install(&world, true);
            let offer = world.offer(store, "7");
            world.publish([offer.clone()]);
            let probe = if store == StoreId::Epic {
                world.epic.clone()
            } else {
                world.gog.clone()
            };
            let b = world.start_with(|s| {
                (s.modes.epic, s.modes.gog) = (StoreMode::Notify, StoreMode::Notify)
            });
            b.first_check().await;
            assert_eq!(b.state(&offer), state(OfferState::Confirmed));
            use crate::db::Next;
            let now = b.clock.now();
            match next {
                "action" => drop(b.engine.db.transition(
                    &offer.id,
                    Next::Action(ActionReason::Captcha),
                    None,
                    now,
                )),
                "échec" => drop(b.engine.db.transition(
                    &offer.id,
                    Next::Failed(FailureReason::Network),
                    None,
                    now,
                )),
                "marketing" => {
                    let db = &b.engine.db;
                    let attempt = db.begin_attempt(&offer.id, now).unwrap();
                    let proof = razzia_contracts::proof::FreeProof::Total {
                        raw: Some("0,00 €".into()),
                    };
                    db.commit_click(attempt, &proof, now).unwrap();
                    db.finish_attempt(attempt, "acquired", Next::Acquired, false, None, now)
                        .unwrap();
                }
                _ => {}
            }
            assert_eq!(b.visit(&offer).await, (vec![], 1), "{store:?} {next}");
            assert_eq!(probe.count(Call::OpenForUser), 1);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_mystery_or_an_odd_reference_never_reaches_the_client() {
    let world = World::new();
    install(&world, true);
    let mystery = Offer {
        kind: OfferKind::Mystery,
        starts_at: Some(world.clock.now() + TimeDelta::days(5)),
        ..world.offer(StoreId::Epic, "surprise")
    };
    let odd = world.offer(StoreId::Steam, "42/../7");
    world.publish([mystery.clone(), odd.clone()]);
    let b = world.start();
    b.first_check().await;
    for offer in [&mystery, &odd] {
        assert_eq!(b.visit(offer).await, (vec![], 1), "{}", offer.id);
    }
}

#[test]
fn older_settings_open_the_client() {
    let mut old = serde_json::to_value(settings(|_| ())).unwrap();
    old.as_object_mut().unwrap().remove("open_in").unwrap();
    let old: Settings = serde_json::from_value(old).unwrap();
    assert_eq!(old.open_in, OpenIn::Client);
}
