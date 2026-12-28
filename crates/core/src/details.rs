//! Fiches des jeux : lues en base, sinon demandées une seule fois. Aucun verrou de boutique et
//! aucun état du moteur ne sont pris : une fiche ne retarde ni un contrôle ni un ajout.

use crate::{
    db::{CachedDetails, DbError, Sheet},
    engine::{Engine, wanted},
};
use chrono::TimeDelta;
use razzia_contracts::{api::*, offer::*, store::StoreError};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard},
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

/// Chargement en arrière-plan : quelques fiches après chaque contrôle réussi, sans se presser.
pub(crate) const SHEETS_PER_CHECK: u32 = 20;
const SHEET_PAUSE: Duration = Duration::from_secs(5);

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

/// Genres connus, gardés en mémoire : chaque instantané les relit.
#[derive(Default)]
pub(crate) struct Shelf {
    sheets: Mutex<HashMap<OfferId, Sheet>>,
    /// Déjà demandées en arrière-plan depuis le lancement : un échec n'est jamais répété.
    tried: Mutex<HashSet<OfferId>>,
}

impl Shelf {
    pub fn new(sheets: HashMap<OfferId, Sheet>) -> Self {
        Self {
            sheets: Mutex::new(sheets),
            ..Self::default()
        }
    }

    fn sheets(&self) -> MutexGuard<'_, HashMap<OfferId, Sheet>> {
        self.sheets.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn tried(&self) -> MutexGuard<'_, HashSet<OfferId>> {
        self.tried.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn genres(&self, id: &OfferId) -> Vec<Genre> {
        match self.sheets().get(id) {
            Some(Sheet::Known { genres, .. }) => genres.clone(),
            _ => vec![],
        }
    }

    /// Vrai si les genres du jeu changent.
    fn put(&self, id: &OfferId, sheet: Sheet) -> bool {
        let before = self.genres(id);
        // Une absence dans une langue n'efface pas les genres lus dans une autre.
        if matches!(sheet, Sheet::Known { .. }) || before.is_empty() {
            self.sheets().insert(id.clone(), sheet);
        }
        before != self.genres(id)
    }
}

impl Engine {
    /// Charge la fiche suivante, après une pause. Tout peut s'arrêter ici à n'importe quel moment.
    pub(crate) async fn load_next_sheet(&self) {
        let offer = match self.next_missing() {
            Ok(Some(offer)) => offer,
            Ok(None) => return self.state().sheets_left = 0,
            Err(e) => {
                tracing::error!("fiches manquantes illisibles : {e}");
                return self.state().sheets_left = 0;
            }
        };
        tokio::time::sleep(SHEET_PAUSE).await;
        let language = self.details_language();
        let key = (offer.id.clone(), language.clone());
        let answer = self
            .requests
            .once(key, self.request(&offer, &language))
            .await;
        self.shelf.tried().insert(offer.id);
        let mut s = self.state();
        s.sheets_left = match answer {
            // Réseau coupé ou boutique muette : inutile d'insister avant le prochain contrôle.
            Err(ApiError::Offline) => 0,
            _ => s.sheets_left.saturating_sub(1),
        };
    }

    /// Boutiques actives seulement. Offres en cours et à venir d'abord, puis l'historique, du plus récent au plus ancien.
    fn next_missing(&self) -> Result<Option<Offer>, DbError> {
        let now = self.clock.now();
        let settings = self.state().settings.clone();
        let (current, past): (Vec<_>, Vec<_>) = (self.db.offers()?.into_iter())
            .filter(|o| {
                o.offer.kind != OfferKind::Mystery && !o.dismissed && wanted(&settings, &o.offer)
            })
            .partition(|o| {
                o.state != OfferState::Expired && o.offer.ends_at.is_none_or(|end| now < end)
            });
        let current = current.into_iter().map(|o| o.offer);
        let mut past: HashMap<OfferId, Offer> = past
            .into_iter()
            .map(|o| (o.offer.id.clone(), o.offer))
            .collect();
        let history = self.db.history()?;
        let history = history.iter().filter_map(|item| past.remove(&item.id));
        let sheets = self.shelf.sheets();
        let tried = self.shelf.tried();
        let missing = |offer: &Offer| {
            let known = match sheets.get(&offer.id) {
                Some(Sheet::Known { outdated, .. }) => !outdated,
                Some(Sheet::Absent(at)) => now - *at < FRESH,
                None => false,
            };
            !known && !tried.contains(&offer.id)
        };
        Ok(current.chain(history).find(missing))
    }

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
        self.request(offer, language).await
    }

    async fn request(&self, offer: &Offer, language: &str) -> Answer {
        let old = self.db.details(&offer.id, language)?;
        let error = if self.state().online {
            let limit = if old.is_some() {
                REFRESH_TIMEOUT
            } else {
                TIMEOUT
            };
            let call = self.discovery.details(offer, language);
            match tokio::time::timeout(limit, call).await {
                Ok(Ok(mut found)) => {
                    // Jeu retiré de la vente, par exemple : ce qu'on en savait reste utile.
                    if is_empty(&found)
                        && let Some(known) = old.and_then(|o| o.details)
                    {
                        found = known;
                    }
                    return Ok(self.keep(offer, language, found));
                }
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
        let sheet = match kept {
            Some(kept) => Sheet::Known {
                genres: kept.genre_codes.clone(),
                outdated: false,
            },
            None => Sheet::Absent(now),
        };
        if self.shelf.put(&offer.id, sheet) {
            self.publish_anyway();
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
        genre_codes: vec![],
        released: None,
        screenshots: vec![],
        trailer: None,
    }
}

/// Rien d'autre que le titre : c'est ainsi que la recherche dit qu'il n'y a pas de fiche.
fn is_empty(d: &GameDetails) -> bool {
    d.description.is_none()
        && d.developer.is_none()
        && d.publisher.is_none()
        && d.genres.is_empty()
        && d.genre_codes.is_empty()
        && d.released.is_none()
        && d.screenshots.is_empty()
        && d.trailer.is_none()
}
