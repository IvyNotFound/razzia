//! Fiches des jeux : lues en base, sinon demandées une seule fois. Aucun verrou de boutique et
//! aucun état du moteur ne sont pris : une fiche ne retarde ni un contrôle ni un ajout.

use crate::{
    db::{CachedDetails, DbError},
    engine::Engine,
};
use chrono::TimeDelta;
use razzia_contracts::{api::*, offer::*, store::StoreError};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::OnceCell;

const FRESH: TimeDelta = TimeDelta::days(30);
/// Une boutique publie parfois la page après l'offre.
const FRESH_ABSENCE: TimeDelta = TimeDelta::days(1);
/// L'utilisateur regarde la fenêtre : mieux vaut une erreur qu'une attente sans fin.
const TIMEOUT: Duration = Duration::from_secs(30);
/// Avec une fiche ancienne à montrer, l'attente ne se justifie plus.
const REFRESH_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_SCREENSHOTS: usize = 6;
const FALLBACK_LANGUAGE: &str = "en";

type Key = (OfferId, String);
type Answer = Result<GameDetails, ApiError>;

/// Demandes en cours. Les clics suivants attendent la même réponse, erreur comprise.
#[derive(Default)]
pub(crate) struct Requests(Mutex<HashMap<Key, Arc<OnceCell<Answer>>>>);

impl Requests {
    /// Si l'appelant qui mène la demande disparaît, le suivant prend le relais.
    async fn once(&self, key: Key, ask: impl Future<Output = Answer>) -> Answer {
        let map = || self.0.lock().unwrap_or_else(|e| e.into_inner());
        let cell = map().entry(key.clone()).or_default().clone();
        let answer = cell.get_or_init(|| ask).await.clone();
        let mut map = map();
        // Une nouvelle demande a pu prendre la place depuis.
        if map.get(&key).is_some_and(|c| Arc::ptr_eq(c, &cell)) {
            map.remove(&key);
        }
        answer
    }
}

impl Engine {
    pub(crate) async fn details(&self, id: OfferId) -> Answer {
        let offer = self.db.offer(&id)?.ok_or(ApiError::UnknownOffer)?.offer;
        // Pas encore un jeu : la boutique n'a rien à en dire.
        if offer.kind == OfferKind::Mystery {
            return Ok(empty(&offer));
        }
        let language = self.details_language();
        if let Some(fresh) = self.fresh(&offer, &language)? {
            return Ok(fresh);
        }
        let key = (id, language.clone());
        self.requests.once(key, self.ask(&offer, &language)).await
    }

    async fn ask(&self, offer: &Offer, language: &str) -> Answer {
        // Une demande a pu aboutir entre la première lecture et celle-ci.
        if let Some(fresh) = self.fresh(offer, language)? {
            return Ok(fresh);
        }
        let old = self.db.details(&offer.id, language)?;
        let error = if self.state().online {
            let limit = if old.is_some() {
                REFRESH_TIMEOUT
            } else {
                TIMEOUT
            };
            let call = self.discovery.details(offer, language);
            match tokio::time::timeout(limit, call).await {
                Ok(Ok(found)) => return Ok(self.keep(offer, language, found)),
                Ok(Err(StoreError::StoreChanged { .. })) => ApiError::StoreChanged,
                Ok(Err(StoreError::Network)) | Err(_) => ApiError::Offline,
                Ok(Err(_)) => ApiError::Internal,
            }
        } else {
            ApiError::Offline
        };
        // Une fiche ancienne vaut mieux qu'une erreur.
        match old {
            Some(old) => Ok(shown(offer, old)),
            None => {
                tracing::warn!(jeu = %offer.id, "fiche indisponible : {error}");
                Err(error)
            }
        }
    }

    fn fresh(&self, offer: &Offer, language: &str) -> Result<Option<GameDetails>, DbError> {
        let now = self.clock.now();
        let cached = self.db.details(&offer.id, language)?.filter(|c| {
            let limit = match c.details {
                Some(_) => FRESH,
                None => FRESH_ABSENCE,
            };
            // Une date future vient d'une horloge corrigée depuis.
            (TimeDelta::zero()..limit).contains(&(now - c.fetched_at))
        });
        Ok(cached.map(|c| shown(offer, c)))
    }

    fn keep(&self, offer: &Offer, language: &str, mut found: GameDetails) -> GameDetails {
        found.id = offer.id.clone();
        if found.title.trim().is_empty() {
            found.title = offer.title.clone();
        }
        found.screenshots.truncate(MAX_SCREENSHOTS);
        let kept = (!is_empty(&found)).then_some(&found);
        let now = self.clock.now();
        if let Err(e) = self.db.save_details(&offer.id, language, kept, now) {
            tracing::error!("fiche non gardée : {e}");
        }
        found
    }

    fn details_language(&self) -> String {
        let chosen = self.state().settings.language.clone();
        chosen
            .into_iter()
            .chain([self.language.clone()])
            .find(|tag| is_tag(tag))
            .unwrap_or_else(|| FALLBACK_LANGUAGE.into())
    }
}

/// L'étiquette finit dans une adresse : rien d'autre que des lettres, des chiffres et des tirets.
fn is_tag(tag: &str) -> bool {
    (2..=35).contains(&tag.len()) && tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn shown(offer: &Offer, cached: CachedDetails) -> GameDetails {
    cached.details.unwrap_or_else(|| empty(offer))
}

fn empty(offer: &Offer) -> GameDetails {
    GameDetails {
        id: offer.id.clone(),
        title: offer.title.clone(),
        description: None,
        language: None,
        developer: None,
        publisher: None,
        genres: vec![],
        released: None,
        screenshots: vec![],
    }
}

/// Rien d'autre que le titre : c'est ainsi que la recherche dit qu'il n'y a pas de fiche.
fn is_empty(d: &GameDetails) -> bool {
    d.description.is_none()
        && d.developer.is_none()
        && d.publisher.is_none()
        && d.genres.is_empty()
        && d.released.is_none()
        && d.screenshots.is_empty()
}
