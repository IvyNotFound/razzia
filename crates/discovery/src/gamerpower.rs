//! GamerPower : un signal, jamais une confirmation.
//!
//! La liste mélange jeux, DLC, bêtas et clés, avec des entrées périmées encore « Active ».
//! Il n'en reste qu'une référence de produit, à vérifier auprès de la boutique.

use crate::{
    PAUSE,
    http::{Fetch, FetchError, Reply, get_json},
    normalize,
};
use chrono::{DateTime, NaiveDateTime, Utc};
use razzia_contracts::offer::{FailureReason, Offer, OfferId, OfferKind, SourceId, StoreId};
use serde::Deserialize;
use serde_json::Value;
use url::Url;

const MAX_HOPS: usize = 3;
const MAX_LINKS: usize = 30;

/// Nom de la boutique dans l'adresse, puis dans le champ `platforms`.
fn names(store: StoreId) -> (&'static str, &'static str) {
    match store {
        StoreId::Epic => ("epic-games-store", "Epic Games Store"),
        StoreId::Gog => ("gog", "GOG"),
        StoreId::Steam => ("steam", "Steam"),
    }
}

/// Une seule requête, limitée aux boutiques actives.
pub(crate) fn list_url(stores: &[StoreId]) -> String {
    let platforms: Vec<_> = StoreId::ALL
        .into_iter()
        .filter(|store| stores.contains(store))
        .map(|store| names(store).0)
        .collect();
    format!(
        "https://www.gamerpower.com/api/filter?platform={}&type=game",
        platforms.join(".")
    )
}

#[derive(Deserialize)]
struct Entry {
    title: String,
    r#type: String,
    status: String,
    platforms: String,
    end_date: String,
    open_giveaway_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Signal {
    pub store: StoreId,
    /// Slug pour Epic et GOG, `appid` pour Steam.
    pub reference: String,
    pub title: String,
}

#[derive(Default)]
pub(crate) struct Signals {
    pub found: Vec<Signal>,
    pub failure: Option<FailureReason>,
}

impl Signal {
    /// Epic hors flux officiel : ni prix, ni dates, jaquette ni `claim_ref` : voir
    /// [`crate::epic::complete`]. La date de fin de GamerPower est approximative : elle n'est pas reprise.
    pub fn into_epic_offer(self) -> Offer {
        Offer {
            id: OfferId::new(StoreId::Epic, &self.reference),
            store: StoreId::Epic,
            kind: OfferKind::Game,
            title: self.title,
            page_url: normalize::page_url(StoreId::Epic, &self.reference),
            product_ref: self.reference,
            claim_ref: None,
            cover_url: None,
            original_price: None,
            starts_at: None,
            ends_at: None,
            sources: vec![SourceId::GamerPower],
            base_game: None,
        }
    }
}

impl Entry {
    fn is_on(&self, platform: &str) -> bool {
        self.platforms.split(',').any(|p| p.trim() == platform)
    }

    fn is_plausible(&self, now: DateTime<Utc>, stores: &[StoreId]) -> bool {
        let excluded = normalize::has_word(
            &self.title,
            &["key", "keys", "dlc", "beta", "demo", "playtest"],
        );
        let current = self.ends_before_doubt().is_some_and(|end| now < end);
        self.r#type == "Game"
            && self.status == "Active"
            && self.is_on("PC")
            && stores.iter().any(|store| self.is_on(names(*store).1))
            && !excluded
            && current
    }

    /// Fuseau non précisé, lu comme UTC. « 23:59 » ne donne que le jour : passé la fin la plus
    /// matinale observée en boutique (14:00 UTC, GOG), l'offre est peut-être déjà terminée.
    /// Sans date, l'entrée est le plus souvent morte.
    fn ends_before_doubt(&self) -> Option<DateTime<Utc>> {
        let end = NaiveDateTime::parse_from_str(&self.end_date, "%Y-%m-%d %H:%M:%S").ok()?;
        let day_only = end.date().and_hms_opt(23, 59, 0)? == end;
        let end = if day_only {
            end.date().and_hms_opt(14, 0, 0)?
        } else {
            end
        };
        Some(end.and_utc())
    }

    /// « Jeu (Epic Games) Giveaway » → « Jeu ».
    fn clean_title(&self) -> Option<String> {
        let title = normalize::title(&self.title)?;
        let title = title.strip_suffix(" Giveaway").unwrap_or(&title);
        let title = ["(Epic Games)", "(GOG)", "(Steam)"]
            .iter()
            .find_map(|store| title.strip_suffix(store))
            .unwrap_or(title)
            .trim_end();
        (!title.is_empty()).then(|| title.to_owned())
    }
}

/// Suit les redirections sans jamais contacter un autre domaine que GamerPower : la page de la
/// boutique est reconnue à son adresse, pas ouverte.
async fn resolve(http: &dyn Fetch, link: &str) -> Result<Option<(StoreId, String)>, FetchError> {
    let Ok(mut url) = Url::parse(link) else {
        return Ok(None);
    };
    for _ in 0..MAX_HOPS {
        if url.scheme() != "https" || url.host_str() != Some("www.gamerpower.com") {
            break;
        }
        match http.get(url.as_str()).await {
            Ok(Reply::Redirect(target)) => match url.join(&target) {
                Ok(next) => url = next,
                Err(_) => return Ok(None),
            },
            // Lien mort ou page sans redirection : cette entrée seulement est perdue.
            Ok(Reply::Body(_)) | Err(FetchError::Missing | FetchError::Changed(_)) => {
                return Ok(None);
            }
            Err(e) => return Err(e),
        }
    }
    Ok(normalize::store_page(&url))
}

pub(crate) async fn signals(http: &dyn Fetch, now: DateTime<Utc>, stores: &[StoreId]) -> Signals {
    let mut signals = Signals::default();
    let entries = match get_json::<Value>(http, &list_url(stores)).await {
        Ok(Value::Array(entries)) => entries,
        // Réponse documentée quand il n'y a rien : `{"status":0,"status_message":"No active…"}`.
        Ok(Value::Object(o)) if o.get("status") == Some(&Value::from(0)) => return signals,
        Ok(_) => {
            signals.failure = Some(FailureReason::StoreChanged);
            return signals;
        }
        Err(e) => {
            signals.failure = Some(e.into());
            return signals;
        }
    };
    let mut plausible = Vec::new();
    for entry in entries {
        match serde_json::from_value::<Entry>(entry) {
            Ok(entry) if entry.is_plausible(now, stores) => plausible.push(entry),
            Ok(_) => {}
            Err(_) => signals.failure = Some(FailureReason::StoreChanged),
        }
    }
    for entry in plausible.iter().take(MAX_LINKS) {
        tokio::time::sleep(PAUSE).await;
        match resolve(http, &entry.open_giveaway_url).await {
            // Une entrée commune à plusieurs boutiques peut mener à une boutique inactive.
            Ok(Some((store, reference))) if stores.contains(&store) => {
                if let Some(title) = entry.clean_title() {
                    signals.found.push(Signal {
                        store,
                        reference,
                        title,
                    });
                }
            }
            Ok(_) => {}
            Err(e) => {
                signals.failure = Some(e.into());
                break;
            }
        }
    }
    signals
}
