//! Scheduling, pause, network, sleep, settings and accounts.

use super::bench::*;
use crate::{Clock, Engine};
use chrono::TimeDelta;
use razzia_contracts::{api::*, offer::*, store::*};
use razzia_fakes::Call;

fn one_epic_offer() -> (World, Offer) {
    let world = World::new();
    let offer = world.offer(StoreId::Epic, "a");
    world.publish([offer.clone()]);
    (world, offer)
}

#[tokio::test(start_paused = true)]
async fn two_simultaneous_checks_click_once() {
    let (world, offer) = one_epic_offer();
    let b = world.start();
    let engine = b.engine.clone();
    let (first, second) = tokio::join!(engine.check_now(), engine.check_now());
    assert_eq!((first, second), (Ok(()), Err(ApiError::Busy)));
    // The started loop already holds its place: a second one returns at once.
    tokio::task::yield_now().await;
    b.engine.run().await;
    minutes(3).await;
    assert_eq!(b.searches(), 1);
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
    assert_eq!(b.clicks(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_check_requested_during_another_is_refused() {
    let (world, _) = one_epic_offer();
    world.epic.hang_at(Some(Point::BeforePermit));
    let b = world.start();
    b.epic.reached().await;
    assert_eq!(b.snapshot().await.phase, Phase::Claiming);
    assert_eq!(b.engine.check_now().await, Err(ApiError::Busy));
}

#[tokio::test(start_paused = true)]
async fn a_window_open_on_the_store_defers_its_offers() {
    let (world, offer) = one_epic_offer();
    let b = world.start();
    let window = hold_window(&b.engine);
    b.first_check().await;
    assert_eq!(b.state(&offer), state(OfferState::Detected));
    assert_eq!(b.epic.fake.calls(), []);
    drop(window);
    minutes(3).await;
    assert_eq!(b.clicks(), 1);
}

/// Imitates a user window left open.
fn hold_window(engine: &Engine) -> impl Drop + '_ {
    struct Held<'a>(&'a Engine, Option<tokio::sync::MutexGuard<'a, ()>>);
    impl Drop for Held<'_> {
        fn drop(&mut self) {
            self.1.take();
            let mut s = self.0.state();
            s.windows.remove(&StoreId::Epic);
            if s.deferred.remove(&StoreId::Epic) {
                s.known.insert(StoreId::Epic);
                self.0.wake.notify_one();
            }
        }
    }
    engine.state().windows.insert(StoreId::Epic);
    Held(engine, engine.stores[&StoreId::Epic].lock.try_lock().ok())
}

#[tokio::test(start_paused = true)]
async fn waking_up_catches_up_a_missed_check() {
    let b = World::new().start();
    b.first_check().await;
    assert_eq!(b.searches(), 1);

    // Short sleep: nothing to catch up on.
    b.clock.jump(TimeDelta::minutes(50));
    b.engine.signal(SystemSignal::Resumed).await;
    minutes(1).await;
    assert_eq!(b.searches(), 1);

    // More than an hour since the last check, far from the six hours of the interval.
    b.clock.jump(TimeDelta::minutes(10));
    let offer = b.offer(StoreId::Epic, "a");
    b.publish([offer.clone()]);
    b.engine.signal(SystemSignal::Resumed).await;
    minutes(3).await;
    assert_eq!(b.searches(), 2);
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
}

#[tokio::test(start_paused = true)]
async fn an_announced_offer_is_claimed_when_it_starts() {
    let world = World::new();
    let offer = Offer {
        starts_at: Some(world.clock.now() + TimeDelta::minutes(90)),
        ..world.offer(StoreId::Epic, "a")
    };
    world.publish([offer.clone()]);
    let b = world.start();
    b.first_check().await;
    let snapshot = b.snapshot().await;
    assert_eq!(snapshot.upcoming.len(), 1);
    let next = snapshot.next_check_at.unwrap() - b.clock.now();
    assert!(next < TimeDelta::minutes(90), "{next}");
    assert_eq!(b.clicks(), 0);
    minutes(92).await;
    assert_eq!(b.clicks(), 1);
    assert_eq!(b.searches(), 2);
}

#[tokio::test(start_paused = true)]
async fn an_idle_engine_only_wakes_for_its_deadlines() {
    let b = World::new().start();
    b.first_check().await;
    minutes(24 * 60).await;
    assert_eq!(b.searches(), 5, "one at startup, then every six hours");
}

#[tokio::test(start_paused = true)]
async fn a_failing_source_backs_off_without_burning_retries() {
    let (world, offer) = one_epic_offer();
    world.sources_fail(vec![SourceFailure {
        source: SourceId::EpicFeed,
        reason: FailureReason::Network,
    }]);
    let b = world.start();
    minutes(4).await;
    assert_eq!(b.snapshot().await.failing_stores, [StoreId::Epic]);
    assert_eq!(b.epic.fake.calls(), []);
    minutes(60).await;
    // 0:30, then +5, +10, +20 minutes; the next one falls at +40.
    assert_eq!(b.searches(), 4);
    b.sources_fail(vec![]);
    minutes(20).await;
    assert_eq!(b.snapshot().await.failing_stores, []);
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
    minutes(120).await;
    assert_eq!(b.searches(), 5);
}

#[tokio::test(start_paused = true)]
async fn an_unreachable_session_is_a_store_failure() {
    let (world, offer) = one_epic_offer();
    world
        .epic
        .fake
        .edit(|s| s.session = Err(StoreError::Network));
    let b = world.start();
    minutes(4).await;
    let snapshot = b.snapshot().await;
    assert_eq!(snapshot.failing_stores, [StoreId::Epic]);
    assert_eq!(snapshot.accounts[0].state, AccountState::Unknown);
    assert_eq!(b.state(&offer), state(OfferState::Confirmed));
    b.epic
        .fake
        .edit(|s| s.session = Ok(SessionStatus::Connected));
    minutes(15).await;
    assert_eq!(b.clicks(), 1);
}

#[tokio::test(start_paused = true)]
async fn nothing_moves_while_offline() {
    let (world, offer) = one_epic_offer();
    let b = world.start();
    b.engine.signal(SystemSignal::NetworkDown).await;
    minutes(60).await;
    let snapshot = b.snapshot().await;
    assert_eq!(
        (snapshot.phase, snapshot.next_check_at),
        (Phase::Offline, None)
    );
    assert_eq!(b.engine.check_now().await, Err(ApiError::Offline));
    assert_eq!(b.searches(), 0);
    b.engine.signal(SystemSignal::NetworkUp).await;
    minutes(3).await;
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
}

#[tokio::test(start_paused = true)]
async fn losing_the_network_during_a_claim_cancels_it_before_the_click() {
    let (world, offer) = one_epic_offer();
    world.epic.hang_at(Some(Point::ClaimStarted));
    let b = world.start();
    b.epic.reached().await;
    b.engine.signal(SystemSignal::NetworkDown).await;
    // The stuck connector is abandoned by the safety timeout.
    minutes(10).await;
    assert_eq!(b.state(&offer), state(OfferState::Confirmed));
    b.epic.hang_at(None);
    b.engine.signal(SystemSignal::NetworkUp).await;
    minutes(3).await;
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
    assert_eq!(b.clicks(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_pause_stops_the_click_and_everything_else() {
    let (world, offer) = one_epic_offer();
    let b = world.start();
    let engine = b.engine.clone();
    b.epic.before_permit(move || engine.state().paused = true);
    b.first_check().await;
    assert_eq!(b.clicks(), 0);
    assert_eq!(b.state(&offer), state(OfferState::Confirmed));
    b.engine.set_paused(true).await.unwrap();
    b.next_check().await;
    let snapshot = b.snapshot().await;
    assert_eq!(
        (snapshot.phase, snapshot.next_check_at),
        (Phase::Paused, None)
    );
    assert_eq!(b.searches(), 1);

    // A check requested by hand refreshes, without adding anything.
    b.engine.check_now().await.unwrap();
    minutes(3).await;
    assert_eq!(b.searches(), 2);
    assert_eq!(b.epic.count(Call::Claim), 1);

    b.epic.before_permit(|| ());
    b.engine.set_paused(false).await.unwrap();
    minutes(3).await;
    assert_eq!(b.clicks(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_loop_ends_on_shutdown() {
    let b = World::new().start();
    b.first_check().await;
    b.engine.signal(SystemSignal::Shutdown).await;
    b.task.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_shutdown_after_the_click_leaves_the_attempt_to_the_next_start() {
    let (world, offer) = one_epic_offer();
    world.epic.fake.edit(|s| s.click_grants = false);
    let b = world.start();
    while b.clicks() == 0 {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    b.engine.signal(SystemSignal::Shutdown).await;
    b.task.await.unwrap();
    let open = b.engine.db.open_attempt().unwrap().unwrap();
    assert!(open.clicked);
    assert_eq!(open.offer_id, offer.id);
}

/// A claim still waiting for the store when its time runs out: the click is on record, ownership
/// concludes, and nothing is clicked again.
#[tokio::test(start_paused = true)]
async fn a_claim_out_of_time_after_the_click_is_only_read_again() {
    for grants in [true, false] {
        let (world, offer) = one_epic_offer();
        world.epic.fake.edit(|s| s.click_grants = grants);
        world.epic.hang_at(Some(Point::Clicked));
        let b = world.start();
        b.epic.reached().await;
        minutes(20).await;
        let wanted = if grants {
            state(OfferState::Acquired)
        } else {
            action(ActionReason::CheckPossession)
        };
        assert_eq!(b.state(&offer), wanted);
        b.next_check().await;
        assert_eq!((b.clicks(), b.epic.count(Call::Claim)), (1, 1));
    }
}

#[tokio::test(start_paused = true)]
async fn settings_are_validated_saved_and_applied() {
    let b = World::new().start();
    for minutes in [0, Settings::MIN_INTERVAL - 1, Settings::MAX_INTERVAL + 1] {
        let bad = settings(|s| s.check_interval_minutes = minutes);
        assert_eq!(
            b.engine.save_settings(bad).await,
            Err(ApiError::InvalidSettings)
        );
    }
    assert_eq!(*b.shell.autostart.lock().unwrap(), None);
    b.first_check().await;
    let hourly = settings(|s| {
        s.check_interval_minutes = 60;
        s.autostart = false;
    });
    b.engine.save_settings(hourly.clone()).await.unwrap();
    assert_eq!(*b.shell.autostart.lock().unwrap(), Some(false));
    assert_eq!(b.snapshot().await.settings, hourly);
    assert_eq!(b.engine.db.settings().unwrap(), hourly);
    minutes(61).await;
    assert_eq!(b.searches(), 2);
}

#[tokio::test(start_paused = true)]
async fn notifications_can_be_turned_off() {
    let world = World::new();
    let offers = ["a", "b"].map(|r| world.offer(StoreId::Epic, r));
    world.publish(offers);
    let b = world.start_with(|s| (s.notify_acquired, s.notify_action) = (false, false));
    b.first_check().await;
    assert_eq!(b.clicks(), 2);
    assert_eq!(b.shell.notices(), []);
}

#[tokio::test(start_paused = true)]
async fn login_and_logout_update_the_account() {
    let b = World::new().start();
    let account = async || b.snapshot().await.accounts[1].clone();
    assert_eq!(account().await.state, AccountState::Disconnected);
    assert_eq!(account().await.checked_at, None);
    b.engine.login(StoreId::Gog).await.unwrap();
    assert_eq!(account().await.state, AccountState::Connected);
    assert!(account().await.checked_at.is_some());
    b.engine.logout(StoreId::Gog).await.unwrap();
    assert_eq!(account().await.state, AccountState::Disconnected);
    assert_eq!(b.gog.count(Call::Logout), 1);

    b.gog
        .fake
        .edit(|s| s.login = Ok(SessionStatus::Disconnected));
    let closed = b.engine.login(StoreId::Gog).await;
    assert_eq!(closed, Err(ApiError::ClosedByUser));
    assert!(!account().await.busy);
}

#[tokio::test(start_paused = true)]
async fn an_unknown_offer_is_refused() {
    let b = World::new().start();
    let id = OfferId::new(StoreId::Epic, "nope");
    assert_eq!(b.engine.open_offer(id).await, Err(ApiError::UnknownOffer));
}

#[tokio::test(start_paused = true)]
async fn a_login_starts_a_full_check_at_once() {
    let (world, known) = one_epic_offer();
    world
        .epic
        .fake
        .edit(|s| s.session = Ok(SessionStatus::Disconnected));
    let b = world.start();
    b.first_check().await;
    assert_eq!(b.clicks(), 0);
    let new = b.offer(StoreId::Epic, "b");
    b.publish([known.clone(), new.clone()]);
    b.engine.login(StoreId::Epic).await.unwrap();
    // Two claims, each followed by a first reading at 5 s.
    tokio::time::sleep(std::time::Duration::from_secs(11)).await;
    assert_eq!(b.searches(), 2);
    for offer in [&known, &new] {
        assert_eq!(b.state(offer), state(OfferState::Acquired));
    }
}

#[tokio::test(start_paused = true)]
async fn a_login_does_not_wait_for_the_startup_delay() {
    let (world, offer) = one_epic_offer();
    let b = world.start();
    b.engine.login(StoreId::Epic).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(6)).await;
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
}

#[tokio::test(start_paused = true)]
async fn a_login_refused_by_the_provider_is_reported() {
    let b = World::new().start();
    b.epic
        .fake
        .edit(|s| s.login = Err(StoreError::LoginRefused));
    let refused = b.engine.login(StoreId::Epic).await;
    assert_eq!(refused, Err(ApiError::LoginRefused));
    assert!(!b.snapshot().await.accounts[0].busy);
}

#[tokio::test(start_paused = true)]
async fn a_declared_game_counts_as_recovered() {
    // Notify mode, connected account.
    let world = World::new();
    let steam = world.offer(StoreId::Steam, "42");
    // Automatic mode, account never connected.
    let epic = world.offer(StoreId::Epic, "a");
    world.publish([steam.clone(), epic.clone()]);
    world
        .epic
        .fake
        .edit(|s| s.session = Ok(SessionStatus::Disconnected));
    let b = world.start();
    b.first_check().await;
    let mut dates = vec![];
    for offer in [&steam, &epic] {
        minutes(1).await;
        dates.push(b.clock.now().timestamp_millis());
        b.engine.mark_owned(offer.id.clone()).await.unwrap();
        minutes(1).await;
        // The second time changes neither the date nor the state to restore.
        b.engine.mark_owned(offer.id.clone()).await.unwrap();
        assert_eq!(b.state(offer), state(OfferState::AlreadyOwned));
    }
    b.next_check().await;
    assert_eq!(b.state(&steam), state(OfferState::AlreadyOwned));
    let history = b.engine.get_history().await.unwrap();
    let items = history.items.iter();
    let items: Vec<_> = items
        .map(|i| (&i.id, i.declared, i.acquired_at.timestamp_millis()))
        .collect();
    assert_eq!(
        items,
        [(&epic.id, true, dates[1]), (&steam.id, true, dates[0])]
    );
    assert_eq!(history.items[0].original_price, epic.original_price);
    assert_eq!(history.saved[0].minor, 2 * 1999);
    assert!(b.snapshot().await.current.iter().all(|o| o.declared));
    let unknown = OfferId::new(StoreId::Epic, "nope");
    let refused = b.engine.mark_owned(unknown).await;
    assert_eq!(refused, Err(ApiError::UnknownOffer));
}

#[tokio::test(start_paused = true)]
async fn a_connected_automatic_store_refuses_a_declaration() {
    let (world, offer) = one_epic_offer();
    world.epic.hang_at(Some(Point::BeforePermit));
    let b = world.start();
    b.epic.reached().await;
    let during = b.engine.mark_owned(offer.id.clone()).await;
    assert_eq!(during, Err(ApiError::Busy));
    // The safety timeout abandons the stuck attempt.
    minutes(20).await;
    let before = b.state(&offer);
    assert_eq!(before, failed(FailureReason::Internal));
    let after = b.engine.mark_owned(offer.id.clone()).await;
    assert_eq!(after, Err(ApiError::Internal));
    assert_eq!(b.state(&offer), before);
}

/// The store already said it was owned: neither counted nor undoable, even if the user declares it.
#[tokio::test(start_paused = true)]
async fn a_game_owned_before_us_never_counts() {
    let world = World::new();
    let offer = world.offer(StoreId::Steam, "42");
    world.publish([offer.clone()]);
    world.steam.fake.edit(|s| {
        s.owned.insert("42".into());
    });
    let b = world.start();
    b.first_check().await;
    b.engine.mark_owned(offer.id.clone()).await.unwrap();
    assert_eq!(b.state(&offer), state(OfferState::AlreadyOwned));
    assert!(!b.snapshot().await.current[0].declared);
    assert!(b.acquired().await.is_empty());
    let refused = b.engine.unmark_owned(offer.id.clone()).await;
    assert_eq!(refused, Err(ApiError::Internal));
}

#[tokio::test(start_paused = true)]
async fn undoing_a_declaration_gives_the_offer_back_without_a_word() {
    let world = World::new();
    let offer = world.offer(StoreId::Steam, "42");
    world.publish([offer.clone()]);
    let b = world.start();
    b.first_check().await;
    let before = b.snapshot().await.current;
    let notices = b.shell.notices();
    assert_eq!(notices.len(), 1);
    for _ in 0..2 {
        b.engine.mark_owned(offer.id.clone()).await.unwrap();
        b.engine.unmark_owned(offer.id.clone()).await.unwrap();
        assert_eq!(b.snapshot().await.current, before);
        assert!(b.acquired().await.is_empty());
    }
    let twice = b.engine.unmark_owned(offer.id.clone()).await;
    assert_eq!(twice, Err(ApiError::Internal));
    b.next_check().await;
    assert_eq!(b.shell.notices(), notices);
    let unknown = b
        .engine
        .unmark_owned(OfferId::new(StoreId::Epic, "nope"))
        .await;
    assert_eq!(unknown, Err(ApiError::UnknownOffer));

    // Declared before it was even announced.
    let world = World::new();
    let offer = world.offer(StoreId::Steam, "42");
    let db = crate::Db::open_in_memory().unwrap();
    db.save_settings(&settings(|_| ())).unwrap();
    db.record_discovered(&offer, world.clock.now()).unwrap();
    world.publish([offer.clone()]);
    let engine = world.engine(db);
    engine.mark_owned(offer.id.clone()).await.unwrap();
    engine.unmark_owned(offer.id.clone()).await.unwrap();
    let task = spawn(&engine);
    let b = Bench {
        world,
        engine,
        task,
    };
    b.first_check().await;
    assert_eq!(b.state(&offer), state(OfferState::Confirmed));
    assert_eq!(b.shell.notices(), []);
}

/// The restored state keeps its reason. An offer already clicked is still not clicked again.
#[tokio::test(start_paused = true)]
async fn undoing_never_allows_a_second_click() {
    let (world, offer) = one_epic_offer();
    world.epic.fake.edit(|s| s.click_grants = false);
    let b = world.start();
    b.first_check().await;
    let uncertain = action(ActionReason::CheckPossession);
    assert_eq!((b.state(&offer), b.clicks()), (uncertain, 1));
    let notify = settings(|s| s.modes.epic = StoreMode::Notify);
    b.engine.save_settings(notify).await.unwrap();
    minutes(5).await;
    b.engine.mark_owned(offer.id.clone()).await.unwrap();
    b.engine.unmark_owned(offer.id.clone()).await.unwrap();
    assert_eq!(b.state(&offer), uncertain);
    b.engine.save_settings(settings(|_| ())).await.unwrap();
    b.engine.check_now().await.unwrap();
    b.next_check().await;
    assert_eq!((b.state(&offer), b.clicks()), (uncertain, 1));
}

#[tokio::test(start_paused = true)]
async fn only_a_live_declaration_can_be_undone() {
    // A verified claim.
    let (world, offer) = one_epic_offer();
    let b = world.start();
    b.first_check().await;
    let refused = b.engine.unmark_owned(offer.id.clone()).await;
    assert_eq!(refused, Err(ApiError::Internal));
    assert_eq!(b.state(&offer), state(OfferState::Acquired));

    // An ended offer: it stays in the history.
    let world = World::new();
    let offer = world.offer(StoreId::Steam, "42");
    world.publish([offer.clone()]);
    let b = world.start();
    b.first_check().await;
    b.engine.mark_owned(offer.id.clone()).await.unwrap();
    b.publish([]);
    minutes(10 * 24 * 60).await;
    let refused = b.engine.unmark_owned(offer.id.clone()).await;
    assert_eq!(refused, Err(ApiError::Internal));
    assert_eq!(b.acquired().await, std::slice::from_ref(&offer.id));

    // During a check of the store.
    let world = World::new();
    let offer = world.offer(StoreId::Steam, "42");
    world.publish([offer.clone()]);
    let b = world.start();
    b.first_check().await;
    b.engine.mark_owned(offer.id.clone()).await.unwrap();
    let other = b.offer(StoreId::Steam, "43");
    b.publish([offer.clone(), other]);
    b.steam.hang_at(Some(Point::Session));
    b.engine.check_now().await.unwrap();
    b.steam.reached().await;
    let busy = b.engine.unmark_owned(offer.id.clone()).await;
    assert_eq!(busy, Err(ApiError::Busy));
}

/// The original price recorded at the declaration no longer moves.
#[tokio::test(start_paused = true)]
async fn a_declared_game_keeps_its_price() {
    let world = World::new();
    let offer = world.offer(StoreId::Steam, "42");
    world.publish([offer.clone()]);
    let b = world.start();
    b.first_check().await;
    b.engine.mark_owned(offer.id.clone()).await.unwrap();
    let mut cheaper = offer.clone();
    cheaper.original_price.as_mut().unwrap().minor = 1;
    b.publish([cheaper]);
    b.next_check().await;
    let history = b.engine.get_history().await.unwrap();
    assert_eq!(history.items[0].original_price, offer.original_price);
}
