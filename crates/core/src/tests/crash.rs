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
async fn crash_at(point: Point, grants: bool) -> (Bench, Offer, TempDb) {
    let file = TempDb::new(&format!("{point:?}-{grants}"));
    let world = World::new();
    let offer = world.offer(StoreId::Epic, "a");
    world.publish([offer.clone()]);
    world.epic.fake.edit(|s| {
        s.recovery = toggles();
        s.click_grants = grants;
    });
    world.epic.hang_at(Some(point));

    let db = file.open();
    db.save_settings(&settings(|_| ())).unwrap();
    let engine = world.engine(db);
    let task = spawn(&engine);
    world.epic.reached().await;
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    drop(engine);

    world.epic.hang_at(None);
    let engine = world.engine(file.open());
    let bench = Bench {
        task: spawn(&engine),
        engine,
        world,
    };
    (bench, offer, file)
}

#[tokio::test(start_paused = true)]
async fn a_crash_before_the_click_starts_over_and_clicks_once() {
    for point in [
        Point::Session,
        Point::OwnsBeforeClaim,
        Point::ClaimStarted,
        Point::RecoverySaved,
        Point::BeforePermit,
    ] {
        let (b, offer, _file) = crash_at(point, true).await;
        assert_eq!(b.clicks(), 0, "{point:?}");
        assert_ne!(b.state(&offer), state(OfferState::Claiming), "{point:?}");
        b.first_check().await;
        assert_eq!(b.clicks(), 1, "{point:?}");
        assert_eq!(b.state(&offer), state(OfferState::Acquired), "{point:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_crash_after_the_click_never_clicks_again() {
    for point in [
        Point::Clicked,
        Point::OwnsAfterClick,
        Point::BeforeSettle,
        Point::AfterSettle,
    ] {
        let (b, offer, _file) = crash_at(point, true).await;
        let claims = b.epic.count(Call::Claim);
        b.first_check().await;
        assert_eq!(b.state(&offer), state(OfferState::Acquired), "{point:?}");
        assert!(b.epic.count(Call::Settle) >= 1, "{point:?}");
        b.next_check().await;
        assert_eq!(b.clicks(), 1, "{point:?}");
        assert_eq!(b.epic.count(Call::Claim), claims, "{point:?}");
        assert_eq!(b.shell.notices().len(), 1, "{point:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_crash_between_the_record_and_the_click_is_treated_as_a_click() {
    let (b, offer, _file) = crash_at(Point::PermitGiven, true).await;
    for _ in 0..5 {
        b.next_check().await;
    }
    assert_eq!(b.clicks(), 0);
    assert_eq!(b.state(&offer), action(ActionReason::CheckPossession));
    assert_eq!(b.epic.count(Call::Claim), 1);
    assert_eq!(b.shell.notices().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_crash_after_a_click_that_gave_nothing_waits_for_the_user() {
    let (b, offer, _file) = crash_at(Point::Clicked, false).await;
    b.first_check().await;
    b.next_check().await;
    assert_eq!(b.clicks(), 1);
    assert_eq!(b.state(&offer), action(ActionReason::CheckPossession));
}

#[tokio::test(start_paused = true)]
async fn a_clicked_attempt_of_a_disabled_store_is_closed_without_contact() {
    let file = TempDb::new("disabled");
    let world = World::new();
    let offer = world.offer(StoreId::Epic, "a");
    world.publish([offer.clone()]);
    world.epic.hang_at(Some(Point::Clicked));
    let db = file.open();
    db.save_settings(&settings(|_| ())).unwrap();
    let engine = world.engine(db);
    let task = spawn(&engine);
    world.epic.reached().await;
    task.abort();
    let _ = task.await;
    drop(engine);

    let db = file.open();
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
}

#[tokio::test(start_paused = true)]
async fn opening_the_offer_resumes_an_interrupted_attempt_first() {
    use razzia_contracts::api::AppApi;
    let (b, offer, _file) = crash_at(Point::Clicked, true).await;
    b.engine.open_offer(offer.id.clone()).await.unwrap();
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
    b.first_check().await;
    assert_eq!(b.clicks(), 1);
}
