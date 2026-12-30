//! Update of razzia: searches, a single announcement, and nothing cut along the way.

use super::bench::*;
use crate::{Clock, Db};
use async_trait::async_trait;
use chrono::TimeDelta;
use razzia_contracts::{api::*, offer::*, update::*};
use razzia_fakes::Call;
use std::{
    sync::{Arc, Mutex, atomic::Ordering},
    time::Duration,
};
use tokio::time::sleep;

/// Fake updater: records the calls, and fails on request.
pub struct FakeUpdater {
    find: Mutex<Result<Option<String>, UpdateError>>,
    pub download: Mutex<Result<(), UpdateError>>,
    delay: Mutex<Duration>,
    calls: Mutex<Vec<&'static str>>,
}

impl FakeUpdater {
    pub fn new(version: &str) -> Arc<Self> {
        Arc::new(Self {
            find: Mutex::new(Ok(Some(version.into()))),
            download: Mutex::new(Ok(())),
            delay: Mutex::default(),
            calls: Mutex::default(),
        })
    }

    pub fn finds(&self, answer: Result<Option<&str>, UpdateError>) {
        *self.find.lock().unwrap() = answer.map(|v| v.map(Into::into));
    }

    pub fn slow(&self, seconds: u64) {
        *self.delay.lock().unwrap() = Duration::from_secs(seconds);
    }

    pub fn count(&self, call: &str) -> usize {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| **c == call)
            .count()
    }

    async fn enter(&self, call: &'static str) {
        self.calls.lock().unwrap().push(call);
        let delay = *self.delay.lock().unwrap();
        sleep(delay).await;
    }
}

#[async_trait]
impl Updater for FakeUpdater {
    async fn find(&self) -> Result<Option<String>, UpdateError> {
        self.enter("find").await;
        self.find.lock().unwrap().clone()
    }

    async fn download(&self) -> Result<(), UpdateError> {
        self.enter("download").await;
        *self.download.lock().unwrap()
    }

    /// The real one closes the application. This one always fails: everything must resume.
    fn install(&self) -> UpdateError {
        self.calls.lock().unwrap().push("install");
        UpdateError::Internal
    }
}

fn world() -> (World, Arc<FakeUpdater>) {
    let updater = FakeUpdater::new("2.0.0");
    let world = World {
        updater: Some(updater.clone()),
        ..World::new()
    };
    (world, updater)
}

pub fn told(version: &str) -> Notice {
    Notice::Update {
        version: version.into(),
    }
}

impl Bench {
    async fn update(&self) -> UpdateView {
        self.snapshot().await.update.unwrap()
    }
}

const DAY: u64 = 24 * 60;

#[tokio::test(start_paused = true)]
async fn a_search_at_startup_then_once_a_day() {
    let (world, updater) = world();
    let b = world.start();
    sleep(Duration::from_secs(29)).await;
    assert_eq!(updater.count("find"), 0);
    minutes(1).await;
    assert_eq!(updater.count("find"), 1);
    let view = b.update().await;
    assert_eq!(
        (view.current.as_str(), view.available.as_deref()),
        ("1", Some("2.0.0"))
    );
    assert_eq!(view.stage, UpdateStage::Idle);
    minutes(DAY - 2).await;
    assert_eq!(updater.count("find"), 1);
    minutes(3).await;
    assert_eq!(updater.count("find"), 2);
    minutes(5 * DAY).await;
    assert_eq!(updater.count("find"), 7);
    assert_eq!(b.shell.notices(), [told("2.0.0")]);
    // Never installed without a request.
    assert_eq!(
        (updater.count("download"), updater.count("install")),
        (0, 0)
    );
}

#[test]
fn a_version_is_announced_once_even_after_a_restart() {
    on_disk("update-told", async |file| {
        let (world, updater) = world();
        let mut seen = vec![];
        for (found, expected) in [("2.0.0", 1), ("2.0.0", 1), ("2.1.0", 2), ("2.1.0", 2)] {
            updater.finds(Ok(Some(found)));
            let db = file.open("razzia");
            db.save_settings(&settings(|_| ())).unwrap();
            let engine = world.engine(db);
            let task = spawn(&engine);
            minutes(2).await;
            engine.signal(SystemSignal::Shutdown).await;
            task.await.unwrap();
            seen = world.shell.notices();
            assert_eq!(seen.len(), expected, "{found}");
        }
        assert_eq!(seen, [told("2.0.0"), told("2.1.0")]);
    });
}

#[tokio::test(start_paused = true)]
async fn without_an_updater_everything_is_silent() {
    let b = World::new().start();
    minutes(3 * DAY).await;
    assert_eq!(b.snapshot().await.update, None);
    assert_eq!(b.engine.search_update().await, Err(ApiError::Internal));
    assert_eq!(b.engine.install_update().await, Err(ApiError::Internal));
    assert_eq!(b.shell.notices(), []);
}

#[tokio::test(start_paused = true)]
async fn the_setting_only_stops_automatic_searches() {
    let (world, updater) = world();
    let b = world.start_with(|s| s.search_updates = false);
    minutes(3 * DAY).await;
    assert_eq!(updater.count("find"), 0);
    let found = b.engine.search_update().await;
    assert_eq!(found, Ok(Some("2.0.0".into())));
    // Seen on screen: no announcement afterwards, and the next search waits a day.
    b.engine.save_settings(settings(|_| ())).await.unwrap();
    minutes(DAY - 1).await;
    assert_eq!(updater.count("find"), 1);
    minutes(2).await;
    assert_eq!(updater.count("find"), 2);
    assert_eq!(b.shell.notices(), []);
}

#[tokio::test(start_paused = true)]
async fn turning_the_setting_on_searches_at_once() {
    let (world, updater) = world();
    let b = world.start_with(|s| s.search_updates = false);
    minutes(10).await;
    b.engine.save_settings(settings(|_| ())).await.unwrap();
    minutes(1).await;
    assert_eq!(updater.count("find"), 1);
}

#[test]
fn older_settings_search_for_updates() {
    let mut old = serde_json::to_value(settings(|_| ())).unwrap();
    for key in ["search_updates", "install_updates"] {
        old.as_object_mut().unwrap().remove(key).unwrap();
    }
    let old: Settings = serde_json::from_value(old).unwrap();
    assert!(old.search_updates && old.install_updates);
}

#[tokio::test(start_paused = true)]
async fn a_failed_search_stays_quiet_and_waits_for_the_network() {
    let (world, updater) = world();
    updater.finds(Err(UpdateError::Network));
    let b = world.start();
    minutes(60).await;
    assert_eq!(
        (updater.count("find"), b.update().await.available),
        (1, None)
    );
    let asked = b.engine.search_update().await;
    assert_eq!(asked, Err(ApiError::Offline));
    // The network comes back: no need to wait until tomorrow.
    b.engine.signal(SystemSignal::NetworkDown).await;
    let offline = b.engine.search_update().await;
    assert_eq!(
        (offline, updater.count("find")),
        (Err(ApiError::Offline), 2)
    );
    updater.finds(Ok(Some("2.0.0")));
    b.engine.signal(SystemSignal::NetworkUp).await;
    minutes(1).await;
    assert_eq!(updater.count("find"), 3);
    // An unstable network does not restart a successful search.
    b.engine.signal(SystemSignal::NetworkDown).await;
    b.engine.signal(SystemSignal::NetworkUp).await;
    minutes(60).await;
    assert_eq!(updater.count("find"), 3);
    // A failure does not erase the version found; a withdrawn release does.
    updater.finds(Err(UpdateError::Internal));
    assert_eq!(b.engine.search_update().await, Err(ApiError::Internal));
    assert_eq!(b.update().await.available.as_deref(), Some("2.0.0"));
    updater.finds(Ok(None));
    assert_eq!(b.engine.search_update().await, Ok(None));
    assert_eq!(b.update().await.available, None);
    assert_eq!(b.engine.install_update().await, Err(ApiError::Internal));
    assert_eq!(b.shell.notices(), [told("2.0.0")]);
}

#[tokio::test(start_paused = true)]
async fn a_silent_server_never_holds_a_check() {
    let (world, updater) = world();
    updater.slow(100_000);
    let offer = world.offer(StoreId::Epic, "a");
    world.publish([offer.clone()]);
    let b = world.start();
    sleep(Duration::from_secs(40)).await;
    assert_eq!(b.update().await.stage, UpdateStage::Searching);
    let twice = b.engine.search_update().await;
    assert_eq!(twice, Err(ApiError::Busy));
    assert_eq!(b.engine.install_update().await, Err(ApiError::Busy));
    minutes(1).await;
    assert_eq!(b.update().await.stage, UpdateStage::Idle);
    b.first_check().await;
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
}

#[tokio::test(start_paused = true)]
async fn nothing_starts_between_the_click_and_the_installation() {
    let (world, updater) = world();
    let offer = world.offer(StoreId::Epic, "a");
    let b = world.start();
    b.first_check().await;
    // A check falls due in the middle of the download.
    b.publish([offer.clone()]);
    minutes(6 * 60 - 10).await;
    let searches = b.searches();
    updater.slow(14 * 60);
    let (installed, ()) = tokio::join!(b.engine.install_update(), async {
        minutes(13).await;
        assert_eq!(b.update().await.stage, UpdateStage::Downloading);
        assert_eq!(b.searches(), searches);
        assert_eq!(b.engine.check_now().await, Err(ApiError::Busy));
        assert_eq!(b.engine.login(StoreId::Epic).await, Err(ApiError::Busy));
        assert_eq!(b.engine.search_update().await, Err(ApiError::Busy));
        assert_eq!(b.engine.install_update().await, Err(ApiError::Busy));
        assert_eq!(b.epic.fake.calls(), []);
    });
    assert_eq!(installed, Err(ApiError::Internal));
    assert_eq!(
        (updater.count("download"), updater.count("install")),
        (1, 1)
    );
    // Failed installation: everything resumes, the late check first.
    b.first_check().await;
    assert_eq!(b.searches(), searches + 1);
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
    let view = b.update().await;
    assert_eq!(
        (view.stage, view.available.as_deref()),
        (UpdateStage::Idle, Some("2.0.0"))
    );
}

#[tokio::test(start_paused = true)]
async fn a_failed_download_installs_nothing() {
    let (world, updater) = world();
    let b = world.start();
    b.first_check().await;
    for (error, expected) in [
        (UpdateError::Network, ApiError::Offline),
        (UpdateError::Refused, ApiError::UpdateRefused),
    ] {
        *updater.download.lock().unwrap() = Err(error);
        assert_eq!(b.engine.install_update().await, Err(expected));
        assert_eq!(b.update().await.stage, UpdateStage::Idle);
    }
    // A frozen download gives way to the checks.
    updater.slow(100_000);
    assert_eq!(b.engine.install_update().await, Err(ApiError::Offline));
    // And so does an abandoned call.
    let gone = tokio::time::timeout(Duration::from_secs(5), b.engine.install_update()).await;
    assert!(gone.is_err());
    assert_eq!(b.update().await.stage, UpdateStage::Idle);
    assert_eq!(b.engine.check_now().await, Ok(()));
    b.engine.signal(SystemSignal::NetworkDown).await;
    assert_eq!(b.engine.install_update().await, Err(ApiError::Offline));
    assert_eq!(updater.count("install"), 0);
}

#[tokio::test(start_paused = true)]
async fn an_update_waits_for_the_end_of_a_check_or_a_claim() {
    for point in [Point::Session, Point::BeforePermit, Point::Clicked] {
        let (world, updater) = world();
        world.publish([world.offer(StoreId::Epic, "a")]);
        world.epic.hang_at(Some(point));
        let b = world.start();
        b.epic.reached().await;
        minutes(2).await;
        assert_eq!(b.update().await.available.as_deref(), Some("2.0.0"));
        assert_eq!(
            b.engine.install_update().await,
            Err(ApiError::Busy),
            "{point:?}"
        );
        assert_eq!(updater.count("download"), 0);
    }

    // Check requested, not started yet.
    let (world, _updater) = world();
    let b = world.start();
    b.first_check().await;
    b.engine.check_now().await.unwrap();
    assert_eq!(b.engine.install_update().await, Err(ApiError::Busy));

    // Store window open.
    minutes(5).await;
    b.engine.state().windows.insert(StoreId::Gog);
    assert_eq!(b.engine.install_update().await, Err(ApiError::Busy));
    b.engine.state().windows.clear();
    assert_eq!(b.engine.install_update().await, Err(ApiError::Internal));
}

/// Click recorded, then a crash: the proof comes before the update. Once the attempt is closed,
/// "claim to check" no longer blocks.
#[tokio::test(start_paused = true)]
async fn an_unfinished_claim_blocks_but_a_doubtful_one_does_not() {
    let (world, updater) = world();
    let offer = world.offer(StoreId::Epic, "a");
    world.publish([offer.clone()]);
    let now = world.clock.now();
    let db = Db::open_in_memory().unwrap();
    db.save_settings(&settings(|_| ())).unwrap();
    db.record_discovered(&offer, now).unwrap();
    db.record_confirmed(&offer, now).unwrap();
    let attempt = db.begin_attempt(&offer.id, now).unwrap();
    let proof = razzia_contracts::proof::FreeProof::Total {
        raw: Some("0,00 €".into()),
    };
    db.commit_click(attempt, &proof, now).unwrap();
    let engine = world.engine(db);
    engine.search_update().await.unwrap();
    let pending = engine.install_update().await;
    assert_eq!(
        (pending, updater.count("download")),
        (Err(ApiError::ClaimPending), 0)
    );
    assert_eq!(
        engine.get_snapshot().await.unwrap().update.unwrap().stage,
        UpdateStage::Idle
    );

    let b = Bench {
        task: spawn(&engine),
        engine,
        world,
    };
    minutes(20).await;
    assert_eq!(b.state(&offer), action(ActionReason::CheckPossession));
    assert_eq!(b.engine.install_update().await, Err(ApiError::Internal));
    assert_eq!(updater.count("install"), 1);
    assert_eq!((b.clicks(), b.epic.count(Call::Claim)), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn quitting_during_the_download_installs_nothing() {
    let (world, updater) = world();
    let b = world.start();
    b.first_check().await;
    updater.slow(60);
    let (installed, ()) = tokio::join!(b.engine.install_update(), async {
        sleep(Duration::from_secs(5)).await;
        b.engine.signal(SystemSignal::Shutdown).await;
    });
    assert_eq!(installed, Err(ApiError::Internal));
    assert_eq!(updater.count("install"), 0);
}

#[tokio::test(start_paused = true)]
async fn nothing_is_announced_before_the_first_run_is_over() {
    let (world, updater) = world();
    let b = world.start_with(|s| s.onboarding_done = false);
    minutes(10).await;
    assert_eq!(updater.count("find"), 1);
    assert_eq!(b.shell.notices(), []);
    b.engine.save_settings(settings(|_| ())).await.unwrap();
    b.clock.jump(TimeDelta::days(1));
    b.next_check().await;
    assert_eq!(b.shell.notices(), [told("2.0.0")]);
}

/// The loop had already chosen a check when the user clicked: it does not start, and its request is
/// not lost.
#[tokio::test(start_paused = true)]
async fn a_check_chosen_just_before_the_click_does_not_start() {
    let (world, _updater) = world();
    let engine = world.engine(Db::open_in_memory().unwrap());
    engine.state().full = true;
    engine.state().update.stage = UpdateStage::Downloading;
    engine.check(crate::schedule::Job::Full).await;
    assert_eq!(world.searches(), 0);
    assert!(engine.state().full && engine.state().running.is_none());
}

/// The database breaks while razzia runs: the update is still possible.
#[tokio::test(start_paused = true)]
async fn a_base_broken_along_the_way_does_not_block_the_update() {
    let (world, updater) = world();
    let b = world.start();
    b.first_check().await;
    let sql = "PRAGMA foreign_keys = OFF; DROP TABLE attempt; DROP TABLE setting;";
    b.engine.db.conn().execute_batch(sql).unwrap();
    assert!(b.engine.get_snapshot().await.is_err());
    let found = b.engine.search_update().await;
    assert_eq!(found, Ok(Some("2.0.0".into())));
    assert_eq!(b.engine.install_update().await, Err(ApiError::Internal));
    assert_eq!(updater.count("install"), 1);
}

// --- Installed without a click ---

fn alone(s: &mut Settings) {
    s.install_updates = true;
}

fn updated(version: &str) -> Notice {
    Notice::Updated {
        version: version.into(),
    }
}

/// (downloads, installations)
fn tries(updater: &FakeUpdater) -> (usize, usize) {
    (updater.count("download"), updater.count("install"))
}

#[tokio::test(start_paused = true)]
async fn the_version_found_at_startup_installs_by_itself() {
    let (world, updater) = world();
    let b = world.start_with(alone);
    sleep(Duration::from_secs(29)).await;
    assert_eq!(updater.count("find"), 0);
    minutes(5).await;
    assert_eq!(tries(&updater), (1, 1));
    // The fake installation failed: the banner and the usual announcement take over.
    let view = b.update().await;
    assert_eq!(
        (view.stage, view.available.as_deref()),
        (UpdateStage::Idle, Some("2.0.0"))
    );
    assert_eq!(b.shell.notices(), [told("2.0.0")]);
    // A version found by a later search waits for a click.
    updater.finds(Ok(Some("2.1.0")));
    minutes(3 * DAY).await;
    assert_eq!(tries(&updater), (1, 1));
    assert_eq!(b.shell.notices(), [told("2.0.0"), told("2.1.0")]);
}

#[tokio::test(start_paused = true)]
async fn a_later_search_never_installs_by_itself() {
    for first in [Ok(None), Err(UpdateError::Network)] {
        let (world, updater) = world();
        updater.finds(first);
        let b = world.start_with(alone);
        b.first_check().await;
        updater.finds(Ok(Some("2.0.0")));
        b.engine.signal(SystemSignal::NetworkDown).await;
        b.engine.signal(SystemSignal::NetworkUp).await;
        minutes(2 * DAY).await;
        assert_eq!(tries(&updater), (0, 0), "{first:?}");
        assert_eq!(b.shell.notices(), [told("2.0.0")]);
    }

    // Searches turned on along the way.
    let (world, updater) = world();
    let b = world.start_with(|s| {
        alone(s);
        s.search_updates = false;
    });
    minutes(10).await;
    b.engine.save_settings(settings(alone)).await.unwrap();
    b.first_check().await;
    assert_eq!((updater.count("find"), tries(&updater)), (1, (0, 0)));
}

/// Claim running, click made, proof being read: the installation comes after all of it.
#[tokio::test(start_paused = true)]
async fn it_waits_for_the_end_of_the_startup_check() {
    let (world, updater) = world();
    let offer = world.offer(StoreId::Epic, "a");
    world.publish([offer.clone()]);
    // GitHub answers once the check has started, and the store takes minutes to show the game.
    updater.slow(1);
    world.epic.late_reads.store(4, Ordering::Relaxed);
    let b = world.start_with(alone);
    minutes(1).await;
    assert_eq!(b.clicks(), 1);
    assert_eq!(b.update().await.available.as_deref(), Some("2.0.0"));
    while b.state(&offer) != state(OfferState::Acquired) {
        assert_eq!(tries(&updater), (0, 0));
        sleep(Duration::from_secs(1)).await;
    }
    minutes(1).await;
    assert_eq!((tries(&updater), b.clicks()), ((1, 1), 1));

    for point in [Point::Session, Point::BeforePermit, Point::Clicked] {
        let (world, updater) = self::world();
        updater.slow(1);
        world.publish([world.offer(StoreId::Epic, "a")]);
        world.epic.hang_at(Some(point));
        let b = world.start_with(alone);
        b.epic.reached().await;
        minutes(2).await;
        assert_eq!(tries(&updater), (0, 0), "{point:?}");
    }
}

/// A click whose effect is unknown, and checks paused: nothing will settle it soon.
#[tokio::test(start_paused = true)]
async fn it_never_installs_over_an_unfinished_claim() {
    let (world, updater) = world();
    let offer = world.offer(StoreId::Epic, "a");
    let now = world.clock.now();
    let db = Db::open_in_memory().unwrap();
    db.save_settings(&settings(alone)).unwrap();
    db.set_paused(true).unwrap();
    db.record_discovered(&offer, now).unwrap();
    db.record_confirmed(&offer, now).unwrap();
    let attempt = db.begin_attempt(&offer.id, now).unwrap();
    let proof = razzia_contracts::proof::FreeProof::Total {
        raw: Some("0,00 €".into()),
    };
    db.commit_click(attempt, &proof, now).unwrap();
    let engine = world.engine(db);
    let _task = spawn(&engine);
    minutes(10).await;
    assert_eq!(tries(&updater), (0, 0));
    assert_eq!(world.shell.notices(), [told("2.0.0")]);
    // Not a try: the next startup may install it.
    assert_eq!(engine.db.update_tried().unwrap(), None);
}

#[tokio::test(start_paused = true)]
async fn a_busy_user_keeps_the_banner() {
    // Before the search, a check or a window started by the user.
    let (world, updater) = world();
    let b = world.start_with(alone);
    b.engine.check_now().await.unwrap();
    b.first_check().await;
    assert_eq!(tries(&updater), (0, 0));
    assert_eq!(b.shell.notices(), [told("2.0.0")]);

    let (world, updater) = self::world();
    let b = world.start_with(alone);
    let _ = b.engine.login(StoreId::Gog).await;
    b.first_check().await;
    assert_eq!(tries(&updater), (0, 0));

    // During the wait: a window opened, or the setting turned off.
    for turned_off in [false, true] {
        let (world, updater) = self::world();
        world.publish([world.offer(StoreId::Epic, "a")]);
        updater.slow(1);
        world.epic.late_reads.store(3, Ordering::Relaxed);
        let b = world.start_with(alone);
        minutes(1).await;
        assert!(b.engine.state().running.is_some());
        if turned_off {
            b.engine.save_settings(settings(|_| ())).await.unwrap();
        } else {
            let _ = b.engine.login(StoreId::Gog).await;
        }
        minutes(20).await;
        assert_eq!(tries(&updater), (0, 0));
        assert!(b.shell.notices().contains(&told("2.0.0")));
    }

    // The tutorial is not over.
    let (world, updater) = self::world();
    let b = world.start_with(|s| {
        alone(s);
        s.onboarding_done = false;
    });
    b.first_check().await;
    assert_eq!((tries(&updater), b.shell.notices()), ((0, 0), vec![]));

    // The user searched by themselves: they are looking at the button.
    let (world, updater) = self::world();
    let b = world.start_with(alone);
    b.engine.search_update().await.unwrap();
    b.first_check().await;
    assert_eq!((updater.count("find"), tries(&updater)), (1, (0, 0)));
    assert_eq!(b.engine.install_update().await, Err(ApiError::Internal));
    b.first_check().await;
    assert_eq!(tries(&updater), (1, 1));
}

/// Whatever stops it: refused signature, cut download, or an installer that changes nothing.
#[test]
fn one_try_per_version_even_after_a_restart() {
    for (name, download, installs) in [
        ("refused", Err(UpdateError::Refused), 0),
        ("cut", Err(UpdateError::Network), 0),
        ("same", Ok(()), 1),
    ] {
        on_disk(&format!("update-tried-{name}"), async |file| {
            let (world, updater) = world();
            *updater.download.lock().unwrap() = download;
            for (found, downloads) in [("2.0.0", 1), ("2.0.0", 1), ("2.1.0", 2), ("2.1.0", 2)] {
                updater.finds(Ok(Some(found)));
                let db = file.open("razzia");
                db.save_settings(&settings(alone)).unwrap();
                let engine = world.engine(db);
                let task = spawn(&engine);
                minutes(10).await;
                assert_eq!(tries(&updater), (downloads, downloads * installs), "{name}");
                assert_eq!(world.shell.notices().last(), Some(&told(found)));
                engine.signal(SystemSignal::Shutdown).await;
                task.await.unwrap();
            }
        });
    }
}

#[test]
fn an_installed_update_is_told_once() {
    on_disk("update-installed", async |file| {
        let (mut world, updater) = world();
        for (version, expected) in [
            ("1", vec![told("2.0.0")]),
            // The old one again: nothing was installed.
            ("1", vec![told("2.0.0")]),
            ("2.0.0", vec![told("2.0.0"), updated("2.0.0")]),
            ("2.0.0", vec![told("2.0.0"), updated("2.0.0")]),
        ] {
            world.version = version;
            if version == "2.0.0" {
                updater.finds(Ok(None));
            }
            let db = file.open("razzia");
            db.save_settings(&settings(alone)).unwrap();
            let engine = world.engine(db);
            let task = spawn(&engine);
            minutes(10).await;
            engine.signal(SystemSignal::Shutdown).await;
            task.await.unwrap();
            assert_eq!(world.shell.notices(), expected, "{version}");
        }
        assert_eq!(tries(&updater), (1, 1));
    });
}

/// Without a trace of the try, a failure would come back at each start.
#[tokio::test(start_paused = true)]
async fn an_unwritable_base_leaves_the_update_to_the_user() {
    let (world, updater) = world();
    let db = Db::open_in_memory().unwrap();
    db.save_settings(&settings(alone)).unwrap();
    let engine = world.engine(db);
    let sql = "CREATE TRIGGER full BEFORE INSERT ON setting WHEN new.key = 'update_tried'
               BEGIN SELECT RAISE(ABORT, 'disk full'); END;";
    engine.db.conn().execute_batch(sql).unwrap();
    let _task = spawn(&engine);
    minutes(10).await;
    assert_eq!(tries(&updater), (0, 0));
    assert_eq!(engine.install_update().await, Err(ApiError::Internal));
    assert_eq!(tries(&updater), (1, 1));
}
