//! Contrôle au démarrage et au réveil, quel que soit l'intervalle.

use super::bench::*;
use crate::{Clock, Engine, engine::Running, schedule::Job};
use chrono::{DateTime, TimeDelta, Utc};
use razzia_contracts::{api::*, offer::*, proof::FreeProof, store::*};
use std::{sync::Arc, time::Duration};
use tokio::time::sleep;

const DAY: u32 = 24 * 60;

fn daily(s: &mut Settings) {
    s.check_interval_minutes = DAY;
}

/// Lance Razzia sur la même base, le temps voulu, puis l'arrête. Rend le nombre de recherches et le
/// prochain contrôle annoncé juste après le lancement.
async fn run(
    world: &World,
    file: &TempDb,
    seconds: u64,
    act: impl AsyncFnOnce(&Arc<Engine>),
) -> (usize, Option<DateTime<Utc>>) {
    let before = world.searches();
    let db = file.open("razzia");
    if db.settings().unwrap() == Settings::default() {
        db.save_settings(&settings(daily)).unwrap();
    }
    let engine = world.engine(db);
    let next = engine.get_snapshot().await.unwrap().next_check_at;
    let task = spawn(&engine);
    act(&engine).await;
    sleep(Duration::from_secs(seconds)).await;
    // Comme un arrêt brutal : rien n'est rangé.
    task.abort();
    let _ = task.await;
    (world.searches() - before, next)
}

async fn nothing(_: &Arc<Engine>) {}

#[test]
fn every_start_checks_unless_the_last_one_is_fresh() {
    on_disk("startup", async |file| {
        let world = World::new();
        let soon = |world: &World| Some(world.clock.now() + TimeDelta::seconds(30));
        let expected = soon(&world);
        let first = world.clock.now() + TimeDelta::seconds(30);
        let (searches, next) = run(&world, file, 120, nothing).await;
        assert_eq!((searches, next), (1, expected));

        // Relancé aussitôt, trois fois : l'intervalle court depuis le contrôle réussi.
        for _ in 0..3 {
            let (searches, next) = run(&world, file, 300, nothing).await;
            assert_eq!(searches, 0);
            let wait = next.unwrap() - first;
            let day = TimeDelta::minutes(DAY.into());
            assert!((wait - day).abs() < TimeDelta::seconds(1), "{wait}");
        }

        // Trente minutes ont passé : le PC allumé le matin n'attend plus des heures.
        world.clock.jump(TimeDelta::minutes(20));
        let expected = soon(&world);
        let second = world.clock.now() + TimeDelta::seconds(30);
        let (searches, next) = run(&world, file, 120, async |engine| {
            sleep(Duration::from_secs(60)).await;
            let next = engine.get_snapshot().await.unwrap().next_check_at;
            let wait = next.unwrap() - second;
            assert!((wait - TimeDelta::minutes(DAY.into())).abs() < TimeDelta::seconds(1));
        })
        .await;
        assert_eq!((searches, next), (1, expected));

        // Horloge reculée : la date enregistrée est dans le futur, elle ne vaut rien.
        world.clock.jump(TimeDelta::hours(-5));
        assert_eq!(run(&world, file, 120, nothing).await.0, 1);
    });
}

/// Seul un contrôle complet et réussi dispense du suivant.
#[test]
fn a_failed_or_cut_check_is_done_again_at_the_next_start() {
    on_disk("startup-failed", async |file| {
        let world = World::new();
        let down = SourceFailure {
            source: SourceId::GogSections,
            reason: FailureReason::Network,
        };
        world.sources_fail(vec![down]);
        assert_eq!(run(&world, file, 60, nothing).await.0, 1);
        assert_eq!(run(&world, file, 60, nothing).await.0, 1);
        // La reprise réussit cinq minutes plus tard : le démarrage suivant s'en contente.
        let (searches, _) = run(&world, file, 400, async |_| {
            sleep(Duration::from_secs(60)).await;
            world.sources_fail(vec![]);
        })
        .await;
        assert_eq!(searches, 2);
        assert_eq!(run(&world, file, 60, nothing).await.0, 0);

        // Arrêt brutal en plein contrôle.
        world.clock.jump(TimeDelta::hours(1));
        world.publish([world.offer(StoreId::Epic, "a")]);
        world.epic.hang_at(Some(Point::Session));
        assert_eq!(run(&world, file, 60, nothing).await.0, 1);
        world.epic.hang_at(None);
        assert_eq!(run(&world, file, 120, nothing).await.0, 1);
        assert_eq!(world.clicks(), 1);
    });
}

/// Une demande faite juste avant l'arrêt n'est pas perdue.
#[test]
fn a_login_or_a_new_mode_is_not_forgotten() {
    on_disk("startup-asked", async |file| {
        let world = World::new();
        run(&world, file, 120, nothing).await;
        run(&world, file, 0, async |engine| {
            engine
                .save_settings(settings(|s| {
                    daily(s);
                    s.modes.gog = StoreMode::Notify;
                }))
                .await
                .unwrap();
        })
        .await;
        assert_eq!(run(&world, file, 120, nothing).await.0, 1);
        run(&world, file, 0, async |engine| {
            engine.login(StoreId::Epic).await.unwrap()
        })
        .await;
        assert_eq!(run(&world, file, 120, nothing).await.0, 1);
        assert_eq!(run(&world, file, 120, nothing).await.0, 0);
    });
}

/// Clic fait, puis arrêt brutal, avec un contrôle récent en mémoire : la preuve est lue quand même,
/// sans recherche ni second clic.
#[test]
fn an_unfinished_click_is_settled_even_without_a_check() {
    on_disk("startup-click", async |file| {
        let world = World::new();
        run(&world, file, 120, nothing).await;
        let offer = world.offer(StoreId::Epic, "a");
        let now = world.clock.now();
        let db = file.open("razzia");
        db.record_discovered(&offer, now).unwrap();
        db.record_confirmed(&offer, now).unwrap();
        let attempt = db.begin_attempt(&offer.id, now).unwrap();
        let proof = FreeProof::Total {
            raw: Some("0,00 €".into()),
        };
        db.commit_click(attempt, &proof, now).unwrap();
        drop(db);
        world.epic.fake.edit(|s| {
            s.owned.insert("a".into());
        });
        let (searches, _) = run(&world, file, 120, async |engine| {
            sleep(Duration::from_secs(100)).await;
            let history = engine.get_history().await.unwrap();
            assert_eq!(history.items.len(), 1);
        })
        .await;
        assert_eq!((searches, world.clicks()), (0, 0));
    });
}

#[tokio::test(start_paused = true)]
async fn a_start_offline_or_paused_waits() {
    let b = World::new().start_with(daily);
    b.engine.signal(SystemSignal::NetworkDown).await;
    assert_eq!(b.snapshot().await.next_check_at, None);
    minutes(180).await;
    assert_eq!(b.searches(), 0);
    b.engine.signal(SystemSignal::NetworkUp).await;
    minutes(1).await;
    assert_eq!(b.searches(), 1);

    let b = World::new().start_with(daily);
    b.engine.set_paused(true).await.unwrap();
    b.clock.jump(TimeDelta::hours(5));
    b.engine.signal(SystemSignal::Resumed).await;
    minutes(180).await;
    assert_eq!((b.searches(), b.snapshot().await.next_check_at), (0, None));
}

#[tokio::test(start_paused = true)]
async fn waking_up_checks_after_an_hour() {
    let b = World::new().start_with(daily);
    b.first_check().await;
    let wake = async |slept: TimeDelta| {
        let before = b.searches();
        b.clock.jump(slept);
        b.engine.signal(SystemSignal::Resumed).await;
        let soon = b.clock.now() + TimeDelta::seconds(15);
        let announced = b.snapshot().await.next_check_at == Some(soon);
        sleep(Duration::from_secs(14)).await;
        assert_eq!(b.searches(), before);
        minutes(5).await;
        let done = b.searches() - before;
        assert_eq!(done == 1, announced);
        done
    };
    assert_eq!(wake(TimeDelta::minutes(40)).await, 0);
    assert_eq!(wake(TimeDelta::minutes(20)).await, 1);
    // Le compte repart de ce contrôle.
    assert_eq!(wake(TimeDelta::minutes(40)).await, 0);
    assert_eq!(wake(TimeDelta::hours(9)).await, 1);
    let next = b.snapshot().await.next_check_at.unwrap() - b.clock.now();
    assert!(
        next > TimeDelta::hours(23) && next < TimeDelta::hours(24),
        "{next}"
    );

    // En pause, un réveil ne demande rien, même pour plus tard.
    b.engine.set_paused(true).await.unwrap();
    assert_eq!(wake(TimeDelta::hours(3)).await, 0);
    let before = b.searches();
    b.engine.set_paused(false).await.unwrap();
    minutes(5).await;
    assert_eq!(b.searches(), before);
}

/// Premier lancement : un contrôle pour montrer les offres pendant le tutoriel, un second à sa fin,
/// qui peut ajouter. Fermer Razzia au milieu n'y change rien.
#[test]
fn the_first_run_still_checks_at_the_end_of_the_tutorial() {
    on_disk("startup-first", async |file| {
        let world = World::new();
        let offer = world.offer(StoreId::Epic, "a");
        world.publish([offer.clone()]);
        let db = file.open("razzia");
        // Différents des réglages par défaut, que `run` remplace.
        db.save_settings(&settings(|s| {
            daily(s);
            s.onboarding_done = false;
        }))
        .unwrap();
        drop(db);
        assert_eq!(run(&world, file, 120, nothing).await.0, 1);
        assert_eq!(world.clicks(), 0);
        let (searches, _) = run(&world, file, 120, async |engine| {
            sleep(Duration::from_secs(60)).await;
            engine.save_settings(settings(|_| ())).await.unwrap();
        })
        .await;
        assert_eq!((searches, world.clicks()), (1, 1));
    });
}

/// Installer une version ne sollicite les boutiques que si une offre en échec est à retenter.
#[test]
fn a_new_version_only_checks_for_a_failed_offer() {
    for failing in [false, true] {
        on_disk(&format!("startup-version-{failing}"), async |file| {
            let mut world = World::new();
            world.publish([world.offer(StoreId::Epic, "a")]);
            if failing {
                let refused = Some(StoreError::Internal("bouton absent"));
                world.epic.fake.edit(|s| s.before_click = refused);
            }
            assert_eq!(run(&world, file, 240, nothing).await.0, 1);
            world.epic.fake.edit(|s| s.before_click = None);
            world.version = "2";
            assert_eq!(
                run(&world, file, 240, nothing).await.0,
                usize::from(failing)
            );
            assert_eq!(world.clicks(), 1);
        });
    }
}

/// Contrôle demandé peu après un autre, réussi, puis coupé net : le démarrage suivant le refait.
#[test]
fn a_cut_check_erases_the_previous_success() {
    on_disk("startup-cut", async |file| {
        let world = World::new();
        run(&world, file, 120, nothing).await;
        world.publish([world.offer(StoreId::Epic, "a")]);
        world.epic.hang_at(Some(Point::Session));
        let (searches, _) = run(&world, file, 5, async |engine| {
            engine.check_now().await.unwrap();
        })
        .await;
        assert_eq!(searches, 1);
        world.epic.hang_at(None);
        assert_eq!(run(&world, file, 120, nothing).await.0, 1);
    });
}

/// Ni une erreur de base, ni un contrôle dépassé par une nouvelle demande ne comptent.
#[tokio::test(start_paused = true)]
async fn only_a_check_that_settles_everything_counts() {
    let world = World::new();
    world.publish([world.offer(StoreId::Epic, "a")]);
    let db = crate::Db::open_in_memory().unwrap();
    db.save_settings(&settings(|_| ())).unwrap();
    let engine = world.engine(db);
    engine.check(Job::Full).await;
    assert!(engine.db.last_full().unwrap().is_some());

    // Mode changé pendant l'ajout.
    world.publish([world.offer(StoreId::Epic, "b")]);
    let other = engine.clone();
    world.epic.before_permit(move || other.state().full = true);
    engine.check(Job::Full).await;
    assert_eq!((world.clicks(), engine.db.last_full().unwrap()), (2, None));

    engine.check(Job::Full).await;
    assert!(engine.db.last_full().unwrap().is_some());
    let sql = "DROP TABLE offer_source";
    engine.db.conn().execute(sql, []).unwrap();
    engine.check(Job::Full).await;
    assert_eq!(engine.db.last_full().unwrap(), None);
}

/// Le contrôle en cours suffit : pas un second juste derrière.
#[tokio::test(start_paused = true)]
async fn waking_up_during_a_check_asks_for_nothing_more() {
    let (world, db) = (World::new(), crate::Db::open_in_memory().unwrap());
    let engine = world.engine(db);
    engine.state().running = Some(Running { manual: false });
    engine.signal(SystemSignal::Resumed).await;
    assert!(!engine.state().full);
}
