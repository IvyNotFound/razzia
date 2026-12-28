//! "Don't show again": the offer stays silent until it ends, and comes back as it was if undone.

use super::bench::*;
use crate::{Clock, db::Next};
use chrono::TimeDelta;
use razzia_contracts::{api::*, offer::*, store::*};
use razzia_fakes::Call;

const CAPTCHA: ActionReason = ActionReason::Captcha;

fn epic() -> (World, Offer) {
    let world = World::new();
    let offer = world.offer(StoreId::Epic, "a");
    world.publish([offer.clone()]);
    (world, offer)
}

/// Click made, answer lost, game not found: "claim to check".
fn uncertain() -> (World, Offer) {
    let (world, offer) = epic();
    world.epic.fake.edit(|s| s.click_grants = false);
    (world, offer)
}

fn stopped_by(error: StoreError) -> (World, Offer) {
    let (world, offer) = epic();
    world.epic.fake.edit(|s| s.before_click = Some(error));
    (world, offer)
}

impl Bench {
    async fn dismiss(&self, offer: &Offer) -> Result<(), ApiError> {
        self.engine.dismiss_offer(offer.id.clone()).await
    }

    async fn restore(&self, offer: &Offer) -> Result<(), ApiError> {
        self.engine.restore_offer(offer.id.clone()).await
    }

    async fn shows(&self, offer: &Offer) -> bool {
        let s = self.snapshot().await;
        s.current
            .iter()
            .chain(&s.upcoming)
            .any(|o| o.id == offer.id)
    }

    /// Rows of the offer and its attempts, with the `dismissed_at` column apart.
    fn rows(&self) -> Vec<String> {
        let conn = self.engine.db.conn();
        let mut out = vec![];
        for table in ["offer", "attempt"] {
            let mut stmt = conn.prepare(&format!("SELECT * FROM {table}")).unwrap();
            let names: Vec<String> = stmt.column_names().map(Into::into).collect();
            let mut rows = stmt.query([]).unwrap();
            while let Some(row) = rows.next().unwrap() {
                for (i, name) in names.iter().enumerate() {
                    if name != "dismissed_at" {
                        out.push(format!("{table}.{name} {:?}", row.get_ref(i).unwrap()));
                    }
                }
            }
        }
        out
    }
}

#[tokio::test(start_paused = true)]
async fn a_dismissed_offer_is_left_alone_until_its_end() {
    for error in [
        StoreError::Action(CAPTCHA),
        StoreError::StoreChanged { what: "button" },
    ] {
        let (world, offer) = stopped_by(error);
        let b = world.start();
        b.first_check().await;
        assert!(b.shows(&offer).await);
        b.dismiss(&offer).await.unwrap();
        assert!(!b.shows(&offer).await);
        let (calls, notices) = (b.epic.fake.calls(), b.shell.notices());
        for _ in 0..4 {
            b.next_check().await;
        }
        b.engine.check_now().await.unwrap();
        b.next_check().await;
        assert_eq!((b.epic.fake.calls(), b.shell.notices()), (calls, notices));
        // The second time has no effect, and the history knows it neither before nor after.
        b.dismiss(&offer).await.unwrap();
        b.publish([]);
        minutes(11 * 24 * 60).await;
        assert_eq!(b.state(&offer), state(OfferState::Expired));
        assert!(b.acquired().await.is_empty());
        assert_eq!(b.restore(&offer).await, Err(ApiError::Internal));
    }
}

/// Every allowed state, recorded click included: not one value changes.
#[tokio::test(start_paused = true)]
async fn restoring_gives_back_the_exact_offer() {
    for (case, clicks) in [("click", 1), ("captcha", 0), ("failure", 0), ("notify", 0)] {
        let (world, offer) = match case {
            "click" => uncertain(),
            "captcha" => stopped_by(StoreError::Action(CAPTCHA)),
            "failure" => stopped_by(StoreError::StoreChanged { what: "button" }),
            _ => epic(),
        };
        let b = world.start_with(|s| {
            if case == "notify" {
                s.modes.epic = StoreMode::Notify;
            }
        });
        b.first_check().await;
        let before = (b.rows(), b.snapshot().await.current);
        let notices = b.shell.notices();
        for _ in 0..2 {
            b.dismiss(&offer).await.unwrap();
            assert!(!b.shows(&offer).await);
            b.restore(&offer).await.unwrap();
            assert_eq!((b.rows(), b.snapshot().await.current), before, "{case}");
        }
        assert_eq!(b.restore(&offer).await, Err(ApiError::Internal));
        assert_eq!(b.clicks(), clicks);
        if case != "failure" {
            b.next_check().await;
            b.next_check().await;
            assert_eq!(b.clicks(), clicks, "{case}");
        }
        assert_eq!(b.shell.notices(), notices, "{case}");
    }
}

#[test]
fn a_dismissal_survives_a_restart() {
    on_disk("dismissed", async |file| {
        let (world, offer) = uncertain();
        let db = file.open("razzia");
        db.save_settings(&settings(|_| ())).unwrap();
        let engine = world.engine(db);
        let task = spawn(&engine);
        minutes(10).await;
        engine.dismiss_offer(offer.id.clone()).await.unwrap();
        engine.signal(SystemSignal::Shutdown).await;
        task.await.unwrap();
        drop(engine);

        let engine = world.engine(file.open("razzia"));
        let calls = world.epic.fake.calls().len();
        let task = spawn(&engine);
        minutes(10).await;
        assert!(engine.get_snapshot().await.unwrap().current.is_empty());
        assert_eq!(world.epic.fake.calls().len(), calls);
        engine.restore_offer(offer.id.clone()).await.unwrap();
        let known = engine.db.offer(&offer.id).unwrap().unwrap();
        assert!(known.clicked && known.action == Some(ActionReason::CheckPossession));
        minutes(400).await;
        assert_eq!(world.clicks(), 1);
        engine.signal(SystemSignal::Shutdown).await;
        task.await.unwrap();
    });
}

/// Only exception: ownership, read one last time when the offer ends, or seen by the user. The game
/// enters the history without being announced.
#[tokio::test(start_paused = true)]
async fn a_possession_seen_later_enters_the_history() {
    for owned in [true, false] {
        let (world, offer) = uncertain();
        let b = world.start();
        b.first_check().await;
        b.dismiss(&offer).await.unwrap();
        let (reads, notices) = (b.epic.count(Call::Owns), b.shell.notices());
        if owned {
            b.epic.fake.edit(|s| {
                s.owned.insert("a".into());
            });
        }
        b.next_check().await;
        assert_eq!(b.epic.count(Call::Owns), reads);
        b.publish([]);
        minutes(12 * 24 * 60).await;
        assert_eq!(b.epic.count(Call::Owns), reads + 1);
        assert_eq!(b.acquired().await.len(), usize::from(owned));
        let end = if owned {
            OfferState::Acquired
        } else {
            OfferState::Expired
        };
        assert_eq!(b.state(&offer), state(end));
        assert_eq!((b.shell.notices(), b.clicks()), (notices, 1));
    }

    let (world, offer) = uncertain();
    let b = world.start();
    b.first_check().await;
    b.dismiss(&offer).await.unwrap();
    b.epic.fake.edit(|s| {
        s.owned.insert("a".into());
    });
    b.engine.open_offer(offer.id.clone()).await.unwrap();
    assert_eq!(b.acquired().await, std::slice::from_ref(&offer.id));
}

#[tokio::test(start_paused = true)]
async fn the_same_game_offered_later_comes_back() {
    // End seen by razzia, or missed because it was not running; click already made or not.
    for seen in [true, false] {
        for clicked in [true, false] {
            let (world, offer) = if clicked {
                uncertain()
            } else {
                stopped_by(StoreError::Action(CAPTCHA))
            };
            let b = world.start();
            b.first_check().await;
            b.dismiss(&offer).await.unwrap();
            let later = Offer {
                ends_at: offer.ends_at.map(|e| e + TimeDelta::days(30)),
                ..offer.clone()
            };
            // Extended before its end: it is the same period.
            let longer = Offer {
                ends_at: offer.ends_at.map(|e| e + TimeDelta::hours(1)),
                ..offer.clone()
            };
            b.publish([longer]);
            b.next_check().await;
            assert!(!b.shows(&offer).await);
            if seen {
                b.publish([]);
                b.clock.jump(TimeDelta::days(12));
                b.next_check().await;
                assert_eq!(b.state(&offer), state(OfferState::Expired));
            } else {
                b.clock.jump(TimeDelta::days(12));
            }
            b.publish([later]);
            b.next_check().await;
            assert!(b.shows(&offer).await, "{seen} {clicked}");
        }
    }
}

/// An unstable source loses the offer then finds it again: still the same period.
#[tokio::test(start_paused = true)]
async fn an_unstable_source_does_not_bring_it_back() {
    let world = World::new();
    let offer = world.offer(StoreId::Epic, "a");
    let db = crate::Db::open_in_memory().unwrap();
    let now = world.clock.now();
    db.record_discovered(&offer, now).unwrap();
    db.dismiss(&offer.id, now).unwrap();
    db.transition(&offer.id, Next::Expired, Some("gone"), now)
        .unwrap();
    db.record_discovered(&offer, now).unwrap();
    let known = db.offer(&offer.id).unwrap().unwrap();
    assert!(known.dismissed && known.state == OfferState::Expired);

    // Without an end date, its disappearance was the only possible end.
    let undated = Offer {
        ends_at: None,
        ..world.offer(StoreId::Epic, "b")
    };
    db.record_discovered(&undated, now).unwrap();
    db.dismiss(&undated.id, now).unwrap();
    db.transition(&undated.id, Next::Expired, Some("gone"), now)
        .unwrap();
    db.record_discovered(&undated, now).unwrap();
    let known = db.offer(&undated.id).unwrap().unwrap();
    assert!(!known.dismissed && known.state == OfferState::Detected);
}

#[tokio::test(start_paused = true)]
async fn only_what_waits_for_the_user_can_be_dismissed() {
    // Acquired, already owned, mystery, unknown.
    let (world, offer) = epic();
    let owned = world.offer(StoreId::Gog, "7");
    let mystery = Offer {
        kind: OfferKind::Mystery,
        ..world.offer(StoreId::Epic, "surprise")
    };
    world.gog.fake.edit(|s| {
        s.owned.insert("7".into());
    });
    world.publish([offer.clone(), owned.clone(), mystery.clone()]);
    let b = world.start();
    b.first_check().await;
    let unknown = b.offer(StoreId::Epic, "missing");
    for refused in [&offer, &owned, &mystery] {
        assert_eq!(b.dismiss(refused).await, Err(ApiError::Internal));
        assert_eq!(b.restore(refused).await, Err(ApiError::Internal));
    }
    assert_eq!(b.dismiss(&unknown).await, Err(ApiError::UnknownOffer));
    assert_eq!(b.restore(&unknown).await, Err(ApiError::UnknownOffer));
    // Razzia is going to add it by itself.
    b.engine
        .db
        .record_discovered(&unknown, b.clock.now())
        .unwrap();
    assert_eq!(b.dismiss(&unknown).await, Err(ApiError::Internal));

    // During an attempt.
    let (world, offer) = epic();
    world.epic.hang_at(Some(Point::BeforePermit));
    let b = world.start();
    b.epic.reached().await;
    assert_eq!(b.dismiss(&offer).await, Err(ApiError::Busy));
}

/// A login does not wake an offer dismissed for an expired session; once restored, it starts again.
#[tokio::test(start_paused = true)]
async fn a_login_leaves_a_dismissed_offer_alone() {
    let expired = StoreError::Action(ActionReason::SessionExpired);
    let (world, offer) = stopped_by(expired);
    let b = world.start();
    b.first_check().await;
    let waiting = action(ActionReason::SessionExpired);
    assert_eq!(b.state(&offer), waiting);
    b.dismiss(&offer).await.unwrap();
    b.epic.fake.edit(|s| s.before_click = None);
    b.engine.login(StoreId::Epic).await.unwrap();
    b.next_check().await;
    assert_eq!((b.state(&offer), b.clicks()), (waiting, 0));
    b.restore(&offer).await.unwrap();
    b.next_check().await;
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
}

/// GOG subscription to remove: the game stays acquired and in the history, without asking for
/// anything more.
#[tokio::test(start_paused = true)]
async fn a_marketing_reminder_can_be_dismissed() {
    let (world, offer) = epic();
    world
        .epic
        .fake
        .edit(|s| s.settle = Err(StoreError::StoreChanged { what: "setting" }));
    let b = world.start();
    b.first_check().await;
    let shown = b.snapshot().await.current;
    assert_eq!(shown[0].action, Some(ActionReason::MarketingOptOut));
    b.dismiss(&offer).await.unwrap();
    let settles = b.epic.count(Call::Settle);
    b.next_check().await;
    assert!(!b.shows(&offer).await);
    assert_eq!(b.epic.count(Call::Settle), settles);
    assert_eq!(b.acquired().await.len(), 1);
    b.restore(&offer).await.unwrap();
    assert_eq!(b.snapshot().await.current, shown);
}

/// Dismissed before it was even announced, then restored: still no announcement.
#[tokio::test(start_paused = true)]
async fn an_offer_dismissed_early_is_never_announced() {
    let (world, offer) = epic();
    let mystery = Offer {
        kind: OfferKind::Mystery,
        ..world.offer(StoreId::Epic, "surprise")
    };
    let db = crate::Db::open_in_memory().unwrap();
    let now = world.clock.now();
    db.save_settings(&settings(|s| s.modes.epic = StoreMode::Notify))
        .unwrap();
    for offer in [&offer, &mystery] {
        db.record_discovered(offer, now).unwrap();
    }
    world.publish([offer.clone(), mystery.clone()]);
    let engine = world.engine(db);
    let b = Bench {
        task: tokio::spawn(async {}),
        engine,
        world,
    };
    assert_eq!(b.dismiss(&mystery).await, Err(ApiError::Internal));
    b.dismiss(&offer).await.unwrap();
    // Last line of defence: the database refuses an attempt on a dismissed offer.
    b.engine.db.record_confirmed(&offer, now).unwrap();
    assert!(b.engine.db.begin_attempt(&offer.id, now).is_err());
    b.restore(&offer).await.unwrap();
    let task = spawn(&b.engine);
    b.first_check().await;
    assert_eq!(b.state(&offer), state(OfferState::Confirmed));
    assert_eq!(b.shell.notices(), []);
    task.abort();
}
