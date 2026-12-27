//! Le processus meurt à chaque étape d'une tentative, puis l'application redémarre.

use super::bench::*;
use razzia_contracts::{offer::*, store::*};
use razzia_fakes::Call;

fn toggles() -> RecoveryData {
    RecoveryData {
        toggles: vec![Toggle {
            key: "marketing".into(),
            enabled: false,
        }],
    }
}

/// Lance, fige à `point`, tue le moteur, relance sur la même base. Le jeu est accordé par la
/// boutique au moment du clic si `grants`.
async fn crash_at(file: &TempDb, point: Point, grants: bool) -> (Bench, Offer) {
    let base = format!("{point:?}");
    let world = World::new();
    let offer = world.offer(StoreId::Epic, "a");
    world.publish([offer.clone()]);
    world.epic.fake.edit(|s| {
        s.recovery = toggles();
        s.click_grants = grants;
    });
    world.epic.hang_at(Some(point));

    let db = file.open(&base);
    db.save_settings(&settings(|_| ())).unwrap();
    let engine = world.engine(db);
    let task = spawn(&engine);
    world.epic.reached().await;
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    drop(engine);

    world.epic.hang_at(None);
    let engine = world.engine(file.open(&base));
    let bench = Bench {
        task: spawn(&engine),
        engine,
        world,
    };
    (bench, offer)
}

#[test]
fn a_crash_before_the_click_starts_over_and_clicks_once() {
    on_disk(
        "a_crash_before_the_click_starts_over_and_clicks_once",
        async |file| {
            for point in [
                Point::Session,
                Point::OwnsBeforeClaim,
                Point::ClaimStarted,
                Point::RecoverySaved,
                Point::BeforePermit,
            ] {
                let (b, offer) = crash_at(file, point, true).await;
                assert_eq!(b.clicks(), 0, "{point:?}");
                assert_ne!(b.state(&offer), state(OfferState::Claiming), "{point:?}");
                b.first_check().await;
                assert_eq!(b.clicks(), 1, "{point:?}");
                assert_eq!(b.state(&offer), state(OfferState::Acquired), "{point:?}");
            }
        },
    );
}

#[test]
fn a_crash_after_the_click_never_clicks_again() {
    on_disk("a_crash_after_the_click_never_clicks_again", async |file| {
        for point in [
            Point::Clicked,
            Point::OwnsAfterClick,
            Point::BeforeSettle,
            Point::AfterSettle,
        ] {
            let (b, offer) = crash_at(file, point, true).await;
            let claims = b.epic.count(Call::Claim);
            b.first_check().await;
            assert_eq!(b.state(&offer), state(OfferState::Acquired), "{point:?}");
            assert!(b.epic.count(Call::Settle) >= 1, "{point:?}");
            b.next_check().await;
            assert_eq!(b.clicks(), 1, "{point:?}");
            assert_eq!(b.epic.count(Call::Claim), claims, "{point:?}");
            assert_eq!(b.shell.notices().len(), 1, "{point:?}");
        }
    });
}

#[test]
fn a_crash_between_the_record_and_the_click_is_treated_as_a_click() {
    on_disk(
        "a_crash_between_the_record_and_the_click_is_treated_as_a_click",
        async |file| {
            let (b, offer) = crash_at(file, Point::PermitGiven, true).await;
            for _ in 0..5 {
                b.next_check().await;
            }
            assert_eq!(b.clicks(), 0);
            assert_eq!(b.state(&offer), action(ActionReason::CheckPossession));
            assert_eq!(b.epic.count(Call::Claim), 1);
            assert_eq!(b.shell.notices().len(), 1);
        },
    );
}

#[test]
fn a_crash_after_a_click_that_gave_nothing_waits_for_the_user() {
    on_disk(
        "a_crash_after_a_click_that_gave_nothing_waits_for_the_user",
        async |file| {
            let (b, offer) = crash_at(file, Point::Clicked, false).await;
            b.first_check().await;
            b.next_check().await;
            assert_eq!(b.clicks(), 1);
            assert_eq!(b.state(&offer), action(ActionReason::CheckPossession));
        },
    );
}

#[test]
fn a_clicked_attempt_of_a_disabled_store_is_closed_without_contact() {
    on_disk(
        "a_clicked_attempt_of_a_disabled_store_is_closed_without_contact",
        async |file| {
            let world = World::new();
            let offer = world.offer(StoreId::Epic, "a");
            world.publish([offer.clone()]);
            world.epic.hang_at(Some(Point::Clicked));
            let db = file.open("disabled");
            db.save_settings(&settings(|_| ())).unwrap();
            let engine = world.engine(db);
            let task = spawn(&engine);
            world.epic.reached().await;
            task.abort();
            let _ = task.await;
            drop(engine);

            let db = file.open("disabled");
            let off = settings(|s| s.modes.epic = razzia_contracts::api::StoreMode::Off);
            db.save_settings(&off).unwrap();
            let calls = world.epic.fake.calls().len();
            let engine = world.engine(db);
            let b = Bench {
                task: spawn(&engine),
                engine,
                world,
            };
            b.first_check().await;
            assert_eq!(b.epic.fake.calls().len(), calls);
            assert_eq!(b.state(&offer), action(ActionReason::CheckPossession));
        },
    );
}

#[test]
fn opening_the_offer_resumes_an_interrupted_attempt_first() {
    on_disk(
        "opening_the_offer_resumes_an_interrupted_attempt_first",
        async |file| {
            use razzia_contracts::api::AppApi;
            let (b, offer) = crash_at(file, Point::Clicked, true).await;
            b.engine.open_offer(offer.id.clone()).await.unwrap();
            assert_eq!(b.state(&offer), state(OfferState::Acquired));
            b.first_check().await;
            assert_eq!(b.clicks(), 1);
        },
    );
}
