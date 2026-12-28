//! Fiches des jeux : une demande au plus, puis la base.

use super::bench::*;
use crate::{Clock, Db};
use chrono::TimeDelta;
use razzia_contracts::{
    api::*,
    offer::*,
    store::{SourceFailure, StoreError},
};
use razzia_fakes::details::{empty, full};
use std::time::Duration;
use tokio::time::Instant;

/// Une offre Epic connue, réseau présent. Sans boucle : seul l'utilisateur demande.
async fn bench(edit: impl FnOnce(&mut Settings)) -> (Bench, Offer) {
    let world = World::new();
    let offer = world.offer(StoreId::Epic, "a");
    let db = Db::open_in_memory().unwrap();
    db.save_settings(&settings(edit)).unwrap();
    db.record_discovered(&offer, world.clock.now()).unwrap();
    let engine = world.engine(db);
    let task = tokio::spawn(async {});
    (
        Bench {
            world,
            engine,
            task,
        },
        offer,
    )
}

impl Bench {
    async fn details(&self, offer: &Offer) -> Result<GameDetails, ApiError> {
        self.engine.get_details(offer.id.clone()).await
    }

    fn answer(&self, answer: Result<GameDetails, StoreError>) {
        *self.discovery.inner.details.lock().unwrap() = Some(answer);
    }

    fn slow(&self, seconds: u64) {
        *self.discovery.inner.details_delay.lock().unwrap() = Duration::from_secs(seconds);
    }

    /// Langues demandées, dans l'ordre.
    fn asked(&self) -> Vec<String> {
        let asked = self.discovery.inner.details_asked.lock().unwrap();
        asked.iter().map(|(_, language)| language.clone()).collect()
    }
}

#[tokio::test(start_paused = true)]
async fn details_are_asked_once_then_read_offline() {
    let (b, offer) = bench(|_| ()).await;
    let first = b.details(&offer).await.unwrap();
    assert_eq!(first, full(&offer.id, &offer.title, "fr-FR"));
    b.engine.signal(SystemSignal::NetworkDown).await;
    assert_eq!(b.details(&offer).await, Ok(first));
    assert_eq!(b.asked().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn clicking_again_waits_for_the_same_request() {
    let (b, offer) = bench(|_| ()).await;
    b.slow(5);
    let (one, two, three) = tokio::join!(b.details(&offer), b.details(&offer), b.details(&offer));
    assert!(one.is_ok() && one == two && two == three);
    assert_eq!(b.asked().len(), 1);

    let other = b.offer(StoreId::Epic, "b");
    b.engine
        .db
        .record_discovered(&other, b.clock.now())
        .unwrap();
    b.answer(Err(StoreError::Network));
    let (one, two) = tokio::join!(b.details(&other), b.details(&other));
    assert_eq!((one, two), (Err(ApiError::Offline), Err(ApiError::Offline)));
    assert_eq!(b.asked().len(), 2);
    // L'échec n'est pas gardé.
    b.answer(Ok(full(&other.id, "b", "fr")));
    assert!(b.details(&other).await.is_ok());
}

#[tokio::test(start_paused = true)]
async fn a_closed_window_hands_its_request_over() {
    let (b, offer) = bench(|_| ()).await;
    b.slow(5);
    let gone = tokio::time::timeout(Duration::from_secs(1), b.details(&offer));
    let (gone, kept) = tokio::join!(gone, b.details(&offer));
    assert!(gone.is_err() && kept.is_ok());
}

#[tokio::test(start_paused = true)]
async fn each_language_has_its_own_details() {
    let (b, offer) = bench(|_| ()).await;
    b.details(&offer).await.unwrap();
    // Le réglage passe avant Windows. Une étiquette douteuse ne part jamais dans une adresse.
    for language in ["de", "x&y=1"] {
        let settings = settings(|s| s.language = Some(language.into()));
        b.engine.save_settings(settings).await.unwrap();
        b.details(&offer).await.unwrap();
    }
    assert_eq!(b.asked(), ["fr-FR", "de"]);

    let world = World {
        language: "",
        ..World::new()
    };
    let offer = world.offer(StoreId::Epic, "a");
    world.publish([offer.clone()]);
    let b = world.start();
    b.first_check().await;
    // Celle-ci vient de l'arrière-plan.
    assert_eq!(b.asked(), ["en"]);
}

#[tokio::test(start_paused = true)]
async fn details_are_refreshed_after_thirty_days() {
    let (b, offer) = bench(|_| ()).await;
    let old = b.details(&offer).await.unwrap();
    b.clock.jump(TimeDelta::days(29));
    b.details(&offer).await.unwrap();
    assert_eq!(b.asked().len(), 1);

    b.clock.jump(TimeDelta::days(1));
    // En panne, muette ou sans réseau : l'ancienne fiche reste, sans longue attente.
    b.answer(Err(StoreError::StoreChanged { what: "titre" }));
    assert_eq!(b.details(&offer).await, Ok(old.clone()));
    b.slow(3600);
    let start = Instant::now();
    assert_eq!(b.details(&offer).await, Ok(old.clone()));
    assert!(start.elapsed() < Duration::from_secs(10));
    b.engine.signal(SystemSignal::NetworkDown).await;
    assert_eq!(b.details(&offer).await, Ok(old));
    assert_eq!(b.asked().len(), 3);

    b.engine.signal(SystemSignal::NetworkUp).await;
    b.slow(0);
    let new = full(&offer.id, "Nouveau titre", "fr");
    b.answer(Ok(new.clone()));
    assert_eq!(b.details(&offer).await, Ok(new.clone()));
    assert_eq!(b.details(&offer).await, Ok(new));
    assert_eq!(b.asked().len(), 4);
}

#[tokio::test(start_paused = true)]
async fn missing_details_are_remembered_for_a_day() {
    let (b, offer) = bench(|_| ()).await;
    let nothing = empty(&offer.id, &offer.title);
    b.answer(Ok(nothing.clone()));
    for _ in 0..2 {
        assert_eq!(b.details(&offer).await, Ok(nothing.clone()));
    }
    assert_eq!(b.asked().len(), 1);
    b.clock.jump(TimeDelta::days(1));
    b.answer(Ok(full(&offer.id, &offer.title, "fr")));
    assert!(b.details(&offer).await.unwrap().description.is_some());
    assert_eq!(b.asked().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn without_details_the_error_is_clear() {
    let (b, offer) = bench(|_| ()).await;
    for (error, expected) in [
        (StoreError::Network, ApiError::Offline),
        (
            StoreError::StoreChanged { what: "titre" },
            ApiError::StoreChanged,
        ),
        (StoreError::Internal("x"), ApiError::Internal),
    ] {
        b.answer(Err(error));
        assert_eq!(b.details(&offer).await, Err(expected));
    }
    b.slow(3600);
    let start = Instant::now();
    assert_eq!(b.details(&offer).await, Err(ApiError::Offline));
    assert!(start.elapsed() < Duration::from_secs(60));

    let before = b.asked().len();
    b.engine.signal(SystemSignal::NetworkDown).await;
    assert_eq!(b.details(&offer).await, Err(ApiError::Offline));
    let unknown = b.engine.get_details(OfferId("epic:inconnue".into())).await;
    assert_eq!(unknown, Err(ApiError::UnknownOffer));
    assert_eq!(b.asked().len(), before);
}

#[tokio::test(start_paused = true)]
async fn past_offers_have_details_and_mystery_games_never_ask() {
    let world = World::new();
    let acquired = world.offer(StoreId::Epic, "a");
    let expired = world.offer(StoreId::Steam, "7");
    let mystery = Offer {
        kind: OfferKind::Mystery,
        ..world.offer(StoreId::Epic, "surprise")
    };
    world.publish([acquired.clone(), expired.clone(), mystery.clone()]);
    let b = world.start();
    b.first_check().await;
    b.publish([]);
    b.clock.jump(TimeDelta::days(11));
    b.next_check().await;
    assert_eq!(b.state(&acquired), state(OfferState::Acquired));
    assert_eq!(b.state(&expired), state(OfferState::Expired));
    for offer in [&acquired, &expired] {
        assert!(b.details(offer).await.unwrap().description.is_some());
    }
    assert_eq!(
        b.details(&mystery).await,
        Ok(empty(&mystery.id, &mystery.title))
    );
    assert_eq!(b.asked().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_slow_request_never_delays_a_check_or_a_claim() {
    let world = World::new();
    let offer = world.offer(StoreId::Epic, "a");
    world.publish([offer.clone()]);
    let b = world.start();
    b.engine
        .db
        .record_discovered(&offer, b.clock.now())
        .unwrap();
    b.slow(3600);
    let engine = b.engine.clone();
    let id = offer.id.clone();
    // Des demandes sans réponse pendant tout le contrôle.
    let reader = tokio::spawn(async move {
        loop {
            let _ = engine.get_details(id.clone()).await;
        }
    });
    b.first_check().await;
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
    assert_eq!(b.clicks(), 1);
    assert!(b.asked().len() > 1);
    reader.abort();

    // Et l'inverse : un ajout figé tient la boutique, la fiche répond quand même.
    let world = World::new();
    let offer = world.offer(StoreId::Epic, "a");
    world.publish([offer.clone()]);
    world.epic.hang_at(Some(Point::BeforePermit));
    let b = world.start();
    b.epic.reached().await;
    assert!(b.details(&offer).await.is_ok());
}

#[tokio::test(start_paused = true)]
async fn an_inconsistent_answer_is_repaired() {
    let (b, offer) = bench(|_| ()).await;
    let mut odd = full(&OfferId("epic:autre".into()), " ", "fr");
    odd.screenshots.extend(odd.screenshots.clone());
    b.answer(Ok(odd));
    let got = b.details(&offer).await.unwrap();
    assert_eq!((&got.id, &got.title), (&offer.id, &offer.title));
    assert_eq!(got.screenshots.len(), 6);
}

// --- Arrière-plan ---

impl Bench {
    fn asked_ids(&self) -> Vec<String> {
        let asked = self.discovery.inner.details_asked.lock().unwrap();
        asked.iter().map(|(id, _)| id.0.clone()).collect()
    }
}

fn with_genres(offer: &Offer, codes: &[Genre]) -> GameDetails {
    GameDetails {
        genre_codes: codes.to_vec(),
        ..full(&offer.id, &offer.title, "fr")
    }
}

#[tokio::test(start_paused = true)]
async fn genres_arrive_by_themselves_and_are_announced() {
    let world = World::new();
    let offer = world.offer(StoreId::Epic, "a");
    world.publish([offer.clone()]);
    let details = with_genres(&offer, &[Genre::Rpg]);
    *world.discovery.inner.details.lock().unwrap() = Some(Ok(details));
    *world.discovery.inner.details_delay.lock().unwrap() = Duration::from_secs(20);
    let b = world.start();
    minutes(1).await;
    assert_eq!(b.snapshot().await.current[0].genre_codes, []);
    let sent = b.shell.phases.lock().unwrap().len();
    minutes(5).await;
    assert_eq!(b.snapshot().await.current[0].genre_codes, [Genre::Rpg]);
    let history = b.engine.get_history().await.unwrap();
    assert_eq!(history.items[0].genre_codes, [Genre::Rpg]);
    assert!(b.shell.phases.lock().unwrap().len() > sent);
    for _ in 0..4 {
        b.next_check().await;
    }
    assert_eq!(b.asked_ids(), ["epic:a"]);
}

/// L'historique n'est pas dans l'instantané : il faut l'annoncer quand même.
#[tokio::test(start_paused = true)]
async fn genres_of_the_history_also_send_a_snapshot() {
    let world = World::new();
    let offer = world.offer(StoreId::Epic, "a");
    world.publish([offer.clone()]);
    let nothing = Err(StoreError::StoreChanged { what: "titre" });
    *world.discovery.inner.details.lock().unwrap() = Some(nothing);
    let b = world.start();
    b.first_check().await;
    b.publish([]);
    b.clock.jump(TimeDelta::days(11));
    b.next_check().await;
    assert!(b.snapshot().await.current.is_empty());
    let sent = b.shell.phases.lock().unwrap().len();
    b.answer(Ok(with_genres(&offer, &[Genre::Puzzle])));
    b.details(&offer).await.unwrap();
    assert_eq!(b.shell.phases.lock().unwrap().len(), sent + 1);
    let history = b.engine.get_history().await.unwrap();
    assert_eq!(history.items[0].genre_codes, [Genre::Puzzle]);
}

#[tokio::test(start_paused = true)]
async fn missing_sheets_load_one_by_one_current_offers_first() {
    let world = World::new();
    let past = ["p1", "p2"].map(|r| world.offer(StoreId::Epic, r));
    let current: Vec<_> = (10..35)
        .map(|n| world.offer(StoreId::Gog, &n.to_string()))
        .collect();
    let off = world.offer(StoreId::Steam, "9");
    let mystery = Offer {
        kind: OfferKind::Mystery,
        ..world.offer(StoreId::Epic, "surprise")
    };
    let db = Db::open_in_memory().unwrap();
    let modes = |s: &mut Settings| {
        (s.modes.gog, s.modes.steam) = (StoreMode::Notify, StoreMode::Off);
    };
    db.save_settings(&settings(modes)).unwrap();
    let now = world.clock.now();
    for offer in &past {
        let ended = Offer {
            ends_at: Some(now + TimeDelta::seconds(1)),
            ..offer.clone()
        };
        db.record_discovered(&ended, now).unwrap();
        db.acquired_by_user(&offer.id, now).unwrap();
    }
    db.record_discovered(&off, now).unwrap();
    db.record_discovered(&mystery, now).unwrap();
    let mut found = current.clone();
    found.push(mystery);
    world.publish(found);
    let engine = world.engine(db);
    let b = Bench {
        task: spawn(&engine),
        engine,
        world,
    };
    // Contrôle à 30 s, puis une fiche toutes les cinq secondes.
    tokio::time::sleep(Duration::from_secs(30 + 12)).await;
    assert_eq!(b.asked_ids().len(), 2);
    minutes(10).await;
    let first = b.asked_ids();
    assert_eq!(first.len(), 20, "limite par contrôle");
    assert!(first.iter().all(|id| id.starts_with("gog:")));
    b.next_check().await;
    let all = b.asked_ids();
    assert_eq!(all.len(), 27);
    let mut last = all[25..].to_vec();
    last.sort();
    assert_eq!(last, ["epic:p1", "epic:p2"]);
}

#[tokio::test(start_paused = true)]
async fn a_failure_is_never_repeated_nor_blocks_the_others() {
    let changed = StoreError::StoreChanged { what: "titre" };
    for (error, per_check) in [(StoreError::Network, 1), (changed, 3)] {
        let world = World::new();
        let offers = ["a", "b", "c"].map(|r| world.offer(StoreId::Epic, r));
        world.publish(offers.clone());
        *world.discovery.inner.details.lock().unwrap() = Some(Err(error));
        let b = world.start();
        b.first_check().await;
        assert_eq!(b.asked().len(), per_check);
        for _ in 0..5 {
            b.next_check().await;
        }
        assert_eq!(b.asked_ids(), ["epic:a", "epic:b", "epic:c"]);
        // L'utilisateur, lui, peut toujours redemander.
        b.answer(Ok(with_genres(&offers[0], &[Genre::Action])));
        assert!(b.details(&offers[0]).await.is_ok());
    }
}

#[tokio::test(start_paused = true)]
async fn an_absent_sheet_waits_a_month_in_the_background() {
    let world = World::new();
    let offer = Offer {
        ends_at: Some(world.clock.now() + TimeDelta::days(90)),
        ..world.offer(StoreId::Epic, "a")
    };
    let db = Db::open_in_memory().unwrap();
    db.record_discovered(&offer, world.clock.now()).unwrap();
    db.save_details(&offer.id, "fr-FR", None, world.clock.now())
        .unwrap();
    db.save_settings(&settings(|_| ())).unwrap();
    world.publish([offer.clone()]);
    let engine = world.engine(db);
    let b = Bench {
        task: spawn(&engine),
        engine,
        world,
    };
    b.clock.jump(TimeDelta::days(29));
    b.first_check().await;
    assert_eq!(b.asked().len(), 0);
    b.clock.jump(TimeDelta::days(1));
    b.next_check().await;
    assert_eq!(b.asked().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_failed_check_loads_nothing() {
    let world = World::new();
    world.publish([world.offer(StoreId::Epic, "a")]);
    world.sources_fail(vec![SourceFailure {
        source: SourceId::GogSections,
        reason: FailureReason::Network,
    }]);
    let b = world.start();
    minutes(4).await;
    assert!(b.searches() > 0);
    assert_eq!(b.asked().len(), 0);
}

/// Une fiche gardée sans codes reste affichée aussitôt, et n'est relue qu'une fois.
#[tokio::test(start_paused = true)]
async fn a_sheet_kept_before_genres_is_read_again_once() {
    let world = World::new();
    let offer = world.offer(StoreId::Epic, "a");
    world.publish([offer.clone()]);
    let db = Db::open_in_memory().unwrap();
    db.save_settings(&settings(|_| ())).unwrap();
    db.record_discovered(&offer, world.clock.now()).unwrap();
    let old = with_genres(&offer, &[]);
    db.save_details(&offer.id, "fr-FR", Some(&old), world.clock.now())
        .unwrap();
    let sql = "UPDATE game_details SET details_json = json_remove(details_json, '$.genre_codes')";
    db.conn().execute(sql, []).unwrap();
    // La boutique ne donne toujours aucun genre connu : ce n'est pas une raison de recommencer.
    *world.discovery.inner.details.lock().unwrap() = Some(Ok(old.clone()));
    let engine = world.engine(db);
    assert_eq!(engine.get_details(offer.id.clone()).await, Ok(old));
    assert!(
        world
            .discovery
            .inner
            .details_asked
            .lock()
            .unwrap()
            .is_empty()
    );
    let b = Bench {
        task: spawn(&engine),
        engine,
        world,
    };
    for _ in 0..4 {
        b.next_check().await;
    }
    assert_eq!(b.asked().len(), 1);
    let sheets = b.engine.db.sheets().unwrap();
    let known = crate::db::Sheet::Known {
        genres: vec![],
        outdated: false,
    };
    assert_eq!(sheets[&offer.id], known);
}

#[tokio::test(start_paused = true)]
async fn a_due_check_interrupts_the_background() {
    let world = World::new();
    world.publish(["a", "b"].map(|r| world.offer(StoreId::Epic, r)));
    *world.discovery.inner.details_delay.lock().unwrap() = Duration::from_secs(29);
    let b = world.start();
    tokio::time::sleep(Duration::from_secs(120)).await;
    while b.snapshot().await.phase != Phase::Idle {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let searches = b.searches();
    b.engine.check_now().await.unwrap();
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert_eq!(b.searches(), searches + 1);
}

/// Fiches de Steam et de GOG gardées avant les bandes-annonces : affichées comme avant, genres
/// compris, et relues une fois en arrière-plan. Celles d'Epic n'en ont jamais.
#[tokio::test(start_paused = true)]
async fn a_sheet_kept_before_trailers_is_read_again_once() {
    let world = World::new();
    let offers = [
        world.offer(StoreId::Epic, "a"),
        world.offer(StoreId::Gog, "7"),
        world.offer(StoreId::Steam, "42"),
    ];
    let long = offers.map(|o| Offer {
        ends_at: Some(world.clock.now() + TimeDelta::days(60)),
        ..o
    });
    world.publish(long.clone());
    let db = Db::open_in_memory().unwrap();
    db.save_settings(&settings(|_| ())).unwrap();
    for offer in &long {
        db.record_discovered(offer, world.clock.now()).unwrap();
        let old = with_genres(offer, &[Genre::Rpg]);
        db.save_details(&offer.id, "fr-FR", Some(&old), world.clock.now())
            .unwrap();
    }
    let sql = "UPDATE game_details SET details_json = json_remove(details_json, '$.trailer')";
    db.conn().execute(sql, []).unwrap();
    // Plus aucune fiche chez la boutique : l'ancienne n'est pas perdue pour autant.
    let nothing = empty(&long[1].id, "x");
    *world.discovery.inner.details.lock().unwrap() = Some(Ok(nothing));
    let engine = world.engine(db);
    let before = engine.get_details(long[1].id.clone()).await.unwrap();
    assert!(before.description.is_some() && before.trailer.is_none());
    assert!(
        world
            .discovery
            .inner
            .details_asked
            .lock()
            .unwrap()
            .is_empty()
    );
    let b = Bench {
        task: spawn(&engine),
        engine,
        world,
    };
    minutes(1).await;
    let codes = |s: AppSnapshot| s.current.into_iter().map(|o| o.genre_codes);
    assert!(codes(b.snapshot().await).all(|c| c == [Genre::Rpg]));
    for _ in 0..4 {
        b.next_check().await;
    }
    let mut asked = b.asked_ids();
    asked.sort();
    assert_eq!(asked, ["gog:7", "steam:42"]);
    assert_eq!(b.details(&long[1]).await.unwrap(), before);
    assert!(codes(b.snapshot().await).all(|c| c == [Genre::Rpg]));
    // Rien à refaire au prochain lancement.
    let outdated =
        |s: &crate::db::Sheet| matches!(s, crate::db::Sheet::Known { outdated: true, .. });
    assert!(!b.engine.db.sheets().unwrap().values().any(outdated));
}
