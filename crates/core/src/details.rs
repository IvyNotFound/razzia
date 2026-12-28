//! Game details: read from the database, otherwise requested only once. No store lock and no engine
//! state are taken: details never delay a check or a claim.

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
/// A store sometimes publishes the page after the offer.
const FRESH_ABSENCE: TimeDelta = TimeDelta::days(1);
/// The user is looking at the window: an error is better than an endless wait.
const TIMEOUT: Duration = Duration::from_secs(30);
/// With old details to show, waiting is no longer justified.
const REFRESH_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_SCREENSHOTS: usize = 6;
const FALLBACK_LANGUAGE: &str = "en";

/// Background loading: a few details after each successful check, without hurry.
pub(crate) const SHEETS_PER_CHECK: u32 = 20;
const SHEET_PAUSE: Duration = Duration::from_secs(5);

type Key = (OfferId, String);
type Answer = Result<GameDetails, ApiError>;

/// Requests in progress. Later clicks wait for the same answer, error included.
#[derive(Default)]
pub(crate) struct Requests(Mutex<HashMap<Key, Arc<OnceCell<Answer>>>>);

impl Requests {
    /// If the caller leading the request goes away, the next one takes over.
    async fn once(&self, key: Key, ask: impl Future<Output = Answer>) -> Answer {
        let map = || self.0.lock().unwrap_or_else(|e| e.into_inner());
        let cell = map().entry(key.clone()).or_default().clone();
        let answer = cell.get_or_init(|| ask).await.clone();
        let mut map = map();
        // A new request may have taken the place since.
        if map.get(&key).is_some_and(|c| Arc::ptr_eq(c, &cell)) {
            map.remove(&key);
        }
        answer
    }
}

/// Known genres, kept in memory: every snapshot reads them.
#[derive(Default)]
pub(crate) struct Shelf {
    sheets: Mutex<HashMap<OfferId, Sheet>>,
    /// Already requested in the background since launch: a failure is never repeated.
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

    /// True if the game's genres change.
    fn put(&self, id: &OfferId, sheet: Sheet) -> bool {
        let before = self.genres(id);
        // An absence in one language does not erase the genres read in another.
        if matches!(sheet, Sheet::Known { .. }) || before.is_empty() {
            self.sheets().insert(id.clone(), sheet);
        }
        before != self.genres(id)
    }
}

impl Engine {
    /// Loads the next details, after a pause. Everything may stop here at any time.
    pub(crate) async fn load_next_sheet(&self) {
        let offer = match self.next_missing() {
            Ok(Some(offer)) => offer,
            Ok(None) => return self.state().sheets_left = 0,
            Err(e) => {
                tracing::error!("missing details unreadable: {e}");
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
            // Network down or store silent: no point in insisting before the next check.
            Err(ApiError::Offline) => 0,
            _ => s.sheets_left.saturating_sub(1),
        };
    }

    /// Active stores only. Current and upcoming offers first, then the history, most recent first.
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
        // Not a game yet: the store has nothing to say about it.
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
        // A request may have completed between the first reading and this one.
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
                    // Game withdrawn from sale, for example: what was known about it is still
                    // useful.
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
        // Old details are better than an error.
        match old {
            Some(old) => Ok(shown(offer, old)),
            None => {
                tracing::warn!(game = %offer.id, "details unavailable: {error}");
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
            // A future date comes from a clock corrected since.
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
            tracing::error!("details not stored: {e}");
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

/// The tag ends up in an address: nothing but letters, digits and dashes.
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

/// Nothing but the title: this is how the search says there are no details.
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
