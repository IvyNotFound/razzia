//! Offres à bout de tentatives : nouvelle version, ou demande de l'utilisateur.

use super::bench::*;
use crate::db::Next;
use chrono::TimeDelta;
use razzia_contracts::{api::*, offer::*, proof::FreeProof};
use razzia_fakes::Call;

fn unreadable() -> FreeProof {
    FreeProof::Total { raw: None }
}

fn free() -> FreeProof {
    FreeProof::Total {
        raw: Some("0,00 €".into()),
    }
}

fn launch(world: World, file: &TempDb) -> Bench {
    let engine = world.engine(file.open("razzia"));
    Bench {
        task: spawn(&engine),
        engine,
        world,
    }
}

/// Une offre Epic que le connecteur lit mal, jusqu'à la dernière tentative automatique.
async fn exhausted(file: &TempDb) -> (Bench, Offer) {
    let world = World::new();
    let offer = world.offer(StoreId::Epic, "a");
    world.publish([offer.clone()]);
    world.epic.fake.edit(|s| s.proof = unreadable());
    let db = file.open("razzia");
    db.save_settings(&settings(|_| ())).unwrap();
    drop(db);
    let b = launch(world, file);
    b.first_check().await;
    for _ in 0..5 {
        b.next_check().await;
    }
    assert_eq!(b.epic.count(Call::Claim), 4);
    assert_eq!(b.state(&offer), failed(FailureReason::TotalUnreadable));
    (b, offer)
}

/// Arrête l'application, modifie le monde, puis la relance sur la même base.
async fn relaunch(b: Bench, file: &TempDb, edit: impl FnOnce(&mut World)) -> Bench {
    let Bench {
        mut world,
        engine,
        task,
    } = b;
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    drop(engine);
    edit(&mut world);
    launch(world, file)
}

#[test]
fn the_same_version_does_not_try_again() {
    on_disk("the_same_version_does_not_try_again", async |file| {
        let (b, offer) = exhausted(file).await;
        let b = relaunch(b, file, |w| w.epic.fake.edit(|s| s.proof = free())).await;
        b.first_check().await;
        b.next_check().await;
        assert_eq!(b.epic.count(Call::Claim), 4);
        assert_eq!(b.state(&offer), failed(FailureReason::TotalUnreadable));
    });
}

#[test]
fn a_new_version_tries_again_and_adds_the_game() {
    on_disk(
        "a_new_version_tries_again_and_adds_the_game",
        async |file| {
            let (b, offer) = exhausted(file).await;
            let b = relaunch(b, file, |w| {
                w.version = "2";
                w.epic.fake.edit(|s| s.proof = free());
            })
            .await;
            b.first_check().await;
            assert_eq!(b.state(&offer), state(OfferState::Acquired));
            assert_eq!(b.clicks(), 1);
        },
    );
}

#[test]
fn a_new_version_gives_the_usual_number_of_tries_once() {
    on_disk(
        "a_new_version_gives_the_usual_number_of_tries_once",
        async |file| {
            let (b, _) = exhausted(file).await;
            let b = relaunch(b, file, |w| w.version = "2").await;
            for _ in 0..7 {
                b.next_check().await;
            }
            assert_eq!(b.epic.count(Call::Claim), 8);
            // Relancer la même version ne redonne rien.
            let b = relaunch(b, file, |_| ()).await;
            b.first_check().await;
            assert_eq!(b.epic.count(Call::Claim), 8);
        },
    );
}

#[test]
fn a_new_version_leaves_an_ended_offer_alone() {
    on_disk("a_new_version_leaves_an_ended_offer_alone", async |file| {
        let (b, offer) = exhausted(file).await;
        let b = relaunch(b, file, |w| {
            w.version = "2";
            w.clock.jump(TimeDelta::days(11));
            w.epic.fake.edit(|s| s.proof = free());
        })
        .await;
        assert_eq!(resets(&b), 0);
        b.first_check().await;
        assert_eq!(b.epic.count(Call::Claim), 4);
        assert_eq!(b.state(&offer), state(OfferState::Expired));
    });
}

fn resets(b: &Bench) -> i64 {
    b.engine
        .db
        .conn()
        .query_row(
            "SELECT count(*) FROM journal WHERE code = 'retries_reset'",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

/// Offre cliquée au premier cycle, revenue, puis à bout de tentatives au second.
async fn clicked_then_exhausted(file: &TempDb) -> (Bench, Offer) {
    let world = World::new();
    world.publish([world.offer(StoreId::Epic, "a")]);
    world.epic.fake.edit(|s| s.click_grants = false);
    let db = file.open("razzia");
    db.save_settings(&settings(|_| ())).unwrap();
    drop(db);
    let b = launch(world, file);
    b.first_check().await;
    assert_eq!(b.clicks(), 1);
    minutes(11 * 24 * 60).await;
    b.epic.fake.edit(|s| s.proof = unreadable());
    let offer = b.offer(StoreId::Epic, "a");
    b.publish([offer.clone()]);
    for _ in 0..6 {
        b.next_check().await;
    }
    assert_eq!(b.epic.count(Call::Claim), 5);
    assert_eq!(b.state(&offer), failed(FailureReason::TotalUnreadable));
    (b, offer)
}

#[test]
fn a_clicked_offer_gets_no_new_try() {
    on_disk("a_clicked_offer_gets_no_new_try", async |file| {
        let (b, offer) = clicked_then_exhausted(file).await;
        let b = relaunch(b, file, |w| {
            w.version = "2";
            w.epic.fake.edit(|s| s.proof = free());
        })
        .await;
        assert_eq!(resets(&b), 0);
        b.first_check().await;
        b.engine.check_now().await.unwrap();
        b.first_check().await;
        assert_eq!(b.epic.count(Call::Claim), 5);
        assert_eq!(b.clicks(), 1);
        assert_eq!(b.state(&offer), failed(FailureReason::TotalUnreadable));
    });
}

#[test]
fn a_new_version_leaves_a_pending_action_alone() {
    on_disk(
        "a_new_version_leaves_a_pending_action_alone",
        async |file| {
            let (b, offer) = exhausted(file).await;
            let captcha = Next::Action(ActionReason::Captcha);
            let now = b.engine.clock.now();
            b.engine
                .db
                .transition(&offer.id, captcha, None, now)
                .unwrap();
            let b = relaunch(b, file, |w| {
                w.version = "2";
                w.epic.fake.edit(|s| s.proof = free());
            })
            .await;
            assert_eq!(resets(&b), 0);
            b.first_check().await;
            b.engine.check_now().await.unwrap();
            b.first_check().await;
            assert_eq!(b.epic.count(Call::Claim), 4);
            assert_eq!(b.state(&offer), action(ActionReason::Captcha));
        },
    );
}

#[test]
fn a_manual_check_tries_once_more_without_looping() {
    on_disk(
        "a_manual_check_tries_once_more_without_looping",
        async |file| {
            let (b, offer) = exhausted(file).await;
            for tries in [5, 6] {
                b.engine.check_now().await.unwrap();
                b.first_check().await;
                assert_eq!(b.epic.count(Call::Claim), tries);
                b.next_check().await;
                b.next_check().await;
                assert_eq!(b.epic.count(Call::Claim), tries);
            }
            b.epic.fake.edit(|s| s.proof = free());
            b.engine.check_now().await.unwrap();
            b.first_check().await;
            assert_eq!(b.state(&offer), state(OfferState::Acquired));
            assert_eq!(b.clicks(), 1);
        },
    );
}

#[test]
fn a_base_without_a_version_counts_as_a_new_one() {
    on_disk(
        "a_base_without_a_version_counts_as_a_new_one",
        async |file| {
            let (b, offer) = exhausted(file).await;
            // Base écrite avant que la version soit notée.
            b.engine
                .db
                .conn()
                .execute("DELETE FROM setting WHERE key = 'version'", [])
                .unwrap();
            let b = relaunch(b, file, |w| w.epic.fake.edit(|s| s.proof = free())).await;
            b.first_check().await;
            assert_eq!(b.state(&offer), state(OfferState::Acquired));
        },
    );
}
