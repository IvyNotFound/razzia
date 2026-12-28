//! Fiches des jeux : une demande au plus, puis la base.

use super::bench::*;
use crate::Clock;
use chrono::TimeDelta;
use razzia_contracts::{api::*, offer::*, store::StoreError};
use razzia_fakes::details::{empty, full};
use std::time::Duration;
use tokio::time::Instant;

/// Une offre Epic connue, réseau présent, contrôle passé.
async fn bench(edit: impl FnOnce(&mut Settings)) -> (Bench, Offer) {
    let world = World::new();
    let offer = world.offer(StoreId::Epic, "a");
    world.publish([offer.clone()]);
    let b = world.start_with(edit);
    b.first_check().await;
    (b, offer)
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
    b.details(&offer).await.unwrap();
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
