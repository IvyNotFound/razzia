//! Steam : services publics de la boutique, sans clé ni compte.
//!
//! `IStoreQueryService/Query` liste ce qui est gratuit et remisé, options d'achat comprises.
//! `IStoreBrowseService/GetItems` rend les mêmes fiches pour des `appid` donnés.
//! Ces services ne sont pas documentés : une forme inattendue est une panne, jamais une offre.

use crate::{
    Found, PAUSE,
    http::{Fetch, FetchError, get_json},
    normalize,
};
use chrono::{DateTime, Utc};
use razzia_contracts::{
    offer::{BaseGame, FailureReason, Offer, OfferId, OfferKind, SourceId, StoreId},
    store::{Confirmation, StoreError},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use url::Url;

/// Au-delà, le filtre a sans doute été ignoré : Steam répond alors avec tout son catalogue.
const MAX_RESULTS: u32 = 100;
const MAX_APPS: usize = 30;
/// `type` d'un jeu et d'un DLC. Démo, bande-son (11) et logiciel (6) ont le leur.
const GAME: u32 = 0;
const DLC: u32 = 4;
const VISIBLE: u32 = 1;

pub(crate) fn service_url(method: &str, mut input: Value, data: Value) -> String {
    input["context"] = json!({ "language": "english", "country_code": "FR" });
    input["data_request"] = data;
    let query: String = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("input_json", &input.to_string())
        .finish();
    format!("https://api.steampowered.com/{method}/v1/?{query}")
}

fn offer_data() -> Value {
    json!({ "include_all_purchase_options": true, "include_assets": true })
}

/// Produits à 0 et en remise. Un free-to-play permanent n'a pas de remise.
pub(crate) fn search_url() -> String {
    let filters =
        json!({ "price_filters": { "only_free_items": true, "min_discount_percent": 1 } });
    service_url(
        "IStoreQueryService/Query",
        json!({ "query": { "start": 0, "count": MAX_RESULTS, "filters": filters } }),
        offer_data(),
    )
}

/// Une seule requête pour tous les `appid`, déjà validés par [`normalize::is_number`].
pub(crate) fn items_url<S: AsRef<str>>(app_ids: &[S]) -> String {
    let ids: Vec<Value> = app_ids
        .iter()
        .filter_map(|id| id.as_ref().parse::<u64>().ok())
        .map(|id| json!({ "appid": id }))
        .collect();
    service_url(
        "IStoreBrowseService/GetItems",
        json!({ "ids": ids }),
        offer_data(),
    )
}

#[derive(Deserialize)]
struct Answer<T> {
    response: T,
}

#[derive(Deserialize)]
struct Search {
    metadata: Metadata,
    #[serde(default)]
    store_items: Vec<Value>,
}

#[derive(Deserialize)]
struct Metadata {
    total_matching_records: u32,
}

#[derive(Deserialize)]
struct Items {
    store_items: Vec<Value>,
}

#[derive(Deserialize)]
struct Status {
    id: u64,
    success: u32,
    visible: bool,
}

#[derive(Deserialize)]
struct Item {
    appid: u64,
    r#type: u32,
    name: String,
    assets: Option<Assets>,
    related_items: Option<Related>,
    /// Absents quand ils sont faux. `is_free` seul ne dit rien : il est vrai aussi pour un jeu
    /// payant marqué `is_free_temporarily`.
    is_free: Option<bool>,
    is_free_temporarily: Option<bool>,
    #[serde(default)]
    purchase_options: Vec<PurchaseOption>,
}

#[derive(Deserialize)]
struct Related {
    parent_appid: Option<u64>,
}

#[derive(Deserialize)]
struct Assets {
    asset_url_format: Option<String>,
    header: Option<String>,
}

#[derive(Deserialize)]
struct PurchaseOption {
    /// Absent pour un lot, qui porte un `bundleid`.
    packageid: Option<u64>,
    /// Absent quand il est faux.
    is_free_to_keep: Option<bool>,
    free_to_keep_ends: Option<i64>,
    final_price_in_cents: String,
    /// Absent sans remise.
    original_price_in_cents: Option<String>,
    formatted_original_price: Option<String>,
}

impl PurchaseOption {
    /// Gratuit et remisé, mais sans l'indicateur attendu : la forme a changé.
    fn is_unexplained(&self) -> bool {
        self.is_free_to_keep.is_none()
            && self.final_price_in_cents == "0"
            && self
                .original_price_in_cents
                .as_ref()
                .is_some_and(|p| p != "0")
    }
}

impl Item {
    fn evaluate(&self, now: DateTime<Utc>) -> Result<Offer, FailureReason> {
        let changed = FailureReason::StoreChanged;
        let kept = FailureReason::NotFreeToKeep;
        let kind = match self.r#type {
            GAME => OfferKind::Game,
            DLC => OfferKind::Dlc,
            _ => return Err(kept),
        };
        if self
            .purchase_options
            .iter()
            .any(PurchaseOption::is_unexplained)
        {
            return Err(changed);
        }
        let mut free = self
            .purchase_options
            .iter()
            .filter(|o| o.is_free_to_keep == Some(true));
        // Plusieurs paquets gratuits : impossible de savoir lequel garde le jeu.
        let (Some(option), None) = (free.next(), free.next()) else {
            return Err(kept);
        };
        let cents = |raw: &str| raw.parse::<u32>().map_err(|_| changed);
        let original = cents(option.original_price_in_cents.as_deref().ok_or(changed)?)?;
        if cents(&option.final_price_in_cents)? != 0 || original == 0 {
            return Err(kept);
        }
        // Aucun code de devise dans la réponse : seul l'affichage la montre.
        let formatted = option.formatted_original_price.as_deref();
        if !formatted.is_some_and(|p| p.ends_with('€')) {
            return Err(changed);
        }
        let ends_at = option
            .free_to_keep_ends
            .filter(|s| *s > 0)
            .and_then(|s| DateTime::from_timestamp(s, 0))
            .ok_or(changed)?;
        if ends_at <= now {
            return Err(FailureReason::Unavailable);
        }
        let package = option.packageid.filter(|id| *id > 0).ok_or(changed)?;
        let app_id = self.appid.to_string();
        let base_game = (kind == OfferKind::Dlc).then(|| self.parent()).flatten();
        Ok(Offer {
            id: OfferId::new(StoreId::Steam, &app_id),
            store: StoreId::Steam,
            kind,
            title: normalize::title(&self.name).ok_or(changed)?,
            claim_ref: Some(package.to_string()),
            page_url: normalize::page_url(StoreId::Steam, &app_id),
            product_ref: app_id,
            cover_url: self.cover(),
            original_price: normalize::price(original, "EUR"),
            starts_at: None,
            ends_at: Some(ends_at),
            sources: vec![SourceId::SteamSearch],
            base_game,
        })
    }

    /// Jeu de base, connu par son seul `appid` : [`with_base_games`] lit le reste.
    fn parent(&self) -> Option<BaseGame> {
        let app_id = self.related_items.as_ref()?.parent_appid?;
        (app_id > 0 && app_id != self.appid).then(|| BaseGame {
            product_ref: app_id.to_string(),
            title: String::new(),
            is_free: None,
        })
    }

    /// Un free-to-play peut vendre un paquet de bienvenue : son indicateur passe avant ses prix.
    fn is_free_game(&self) -> Option<bool> {
        let temporary = self.is_free_temporarily == Some(true);
        if self.is_free == Some(true) && !temporary {
            return Some(true);
        }
        let sold = self.purchase_options.iter().any(|o| {
            let price = o
                .original_price_in_cents
                .as_ref()
                .unwrap_or(&o.final_price_in_cents);
            o.packageid.is_some() && price.parse::<u32>().is_ok_and(|p| p > 0)
        });
        sold.then_some(false)
    }

    fn cover(&self) -> Option<String> {
        let assets = self.assets.as_ref()?;
        let path = assets
            .asset_url_format
            .as_ref()?
            .replace("${FILENAME}", assets.header.as_ref()?);
        let base = "https://shared.akamai.steamstatic.com/store_item_assets/";
        let url = Url::parse(base).ok()?.join(&path).ok()?;
        normalize::image_url(StoreId::Steam, url.as_str())
    }
}

/// `Ok(None)` : produit retiré ou indisponible dans le pays, sa fiche est alors presque vide.
fn read(value: Value) -> Result<Option<Item>, FetchError> {
    let changed = |_| FetchError::Changed("fiche Steam");
    let status = Status::deserialize(&value).map_err(changed)?;
    if status.success != VISIBLE || !status.visible {
        return Ok(None);
    }
    let item: Item = serde_json::from_value(value).map_err(changed)?;
    if item.appid == status.id {
        Ok(Some(item))
    } else {
        Err(FetchError::Changed("appid Steam"))
    }
}

/// Offres trouvées, et `appid` de toutes les fiches lues.
#[derive(Default)]
pub(crate) struct Listed {
    pub found: Found,
    pub app_ids: Vec<String>,
}

fn evaluate_all(values: Vec<Value>, now: DateTime<Utc>) -> Listed {
    let mut listed = Listed::default();
    for value in values {
        match read(value) {
            Ok(Some(item)) => {
                listed.app_ids.push(item.appid.to_string());
                listed.found.push(item.evaluate(now));
            }
            Ok(None) => {}
            Err(e) => listed.found.fail(e.into()),
        }
    }
    listed
}

/// Complète les DLC avec leur jeu de base, en une requête. Jeu retiré de la vente ou non nommé :
/// `None`. Une panne est signalée, et les jeux restent.
async fn with_base_games(http: &dyn Fetch, mut found: Found) -> Found {
    let mut wanted: Vec<String> = found
        .offers
        .iter()
        .filter_map(|o| o.base_game.as_ref())
        .map(|base| base.product_ref.clone())
        .collect();
    wanted.sort_unstable();
    wanted.dedup();
    let mut bases: HashMap<String, BaseGame> = HashMap::new();
    for app_ids in wanted.chunks(MAX_APPS) {
        tokio::time::sleep(PAUSE).await;
        let values = match items(http, app_ids).await {
            Ok(values) => values,
            Err(e) => {
                found.fail(e.into());
                break;
            }
        };
        for value in values {
            match read(value) {
                Ok(Some(item)) if item.r#type == GAME => {
                    if let Some(title) = normalize::title(&item.name) {
                        let app_id = item.appid.to_string();
                        let base = BaseGame {
                            product_ref: app_id.clone(),
                            title,
                            is_free: item.is_free_game(),
                        };
                        bases.insert(app_id, base);
                    }
                }
                Ok(_) => {}
                Err(e) => found.fail(e.into()),
            }
        }
    }
    let failed = found.failure.is_some();
    found.offers.retain_mut(|offer| {
        let Some(base) = offer.base_game.take() else {
            return true;
        };
        offer.base_game = bases.get(&base.product_ref).cloned();
        // Panne : le DLC attend la prochaine recherche plutôt que de perdre son jeu de base.
        offer.base_game.is_some() || !failed
    });
    found
}

pub(crate) async fn search(http: &dyn Fetch, now: DateTime<Utc>) -> Listed {
    let failed = |e| Listed {
        found: Found::failed(e),
        app_ids: vec![],
    };
    let answer: Answer<Search> = match get_json(http, &search_url()).await {
        Ok(answer) => answer,
        Err(e) => return failed(e),
    };
    let Search {
        metadata,
        store_items,
    } = answer.response;
    let total = metadata.total_matching_records;
    if total > MAX_RESULTS || (total > 0 && store_items.is_empty()) {
        return failed(FetchError::Changed("recherche Steam"));
    }
    let Listed { found, app_ids } = evaluate_all(store_items, now);
    Listed {
        found: with_base_games(http, found).await,
        app_ids,
    }
}

async fn items(http: &dyn Fetch, app_ids: &[String]) -> Result<Vec<Value>, FetchError> {
    let answer: Answer<Items> = get_json(http, &items_url(app_ids)).await?;
    Ok(answer.response.store_items)
}

/// Produits signalés ailleurs et absents de la recherche.
pub(crate) async fn check(http: &dyn Fetch, app_ids: &[String], now: DateTime<Utc>) -> Found {
    if app_ids.is_empty() {
        return Found::default();
    }
    let app_ids = &app_ids[..app_ids.len().min(MAX_APPS)];
    let mut found = match items(http, app_ids).await {
        Ok(values) => evaluate_all(values, now).found,
        Err(e) => return Found::failed(e),
    };
    found.offers.retain(|o| app_ids.contains(&o.product_ref));
    with_base_games(http, found).await
}

pub(crate) async fn confirm(
    http: &dyn Fetch,
    offer: &Offer,
    now: DateTime<Utc>,
) -> Result<Confirmation, StoreError> {
    if !normalize::is_number(&offer.product_ref) {
        return Err(StoreError::Internal("appid invalide"));
    }
    let changed = StoreError::StoreChanged {
        what: "fiche Steam",
    };
    let wanted = std::slice::from_ref(&offer.product_ref);
    let mut values = items(http, wanted).await?;
    let (Some(value), true) = (values.pop(), values.is_empty()) else {
        return Err(changed);
    };
    if value["id"].as_u64().map(|id| id.to_string()).as_ref() != Some(&offer.product_ref) {
        return Err(changed);
    }
    let Some(item) = read(value)? else {
        return Ok(Confirmation::Rejected(FailureReason::Unavailable));
    };
    match item.evaluate(now) {
        Ok(fresh) => {
            let found = Found {
                offers: vec![fresh],
                failure: None,
            };
            let mut found = with_base_games(http, found).await;
            match (found.offers.pop(), found.failure) {
                (Some(fresh), _) => Ok(Confirmation::Confirmed(Box::new(fresh))),
                (None, Some(FailureReason::Network | FailureReason::Unavailable)) => {
                    Err(StoreError::Network)
                }
                (None, _) => Err(changed),
            }
        }
        Err(FailureReason::StoreChanged) => Err(changed),
        Err(reason) => Ok(Confirmation::Rejected(reason)),
    }
}
