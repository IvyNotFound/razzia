//! Steam : la recherche propose, `appdetails` tranche.
//!
//! La recherche mélange DLC et jeux encore payants. `appdetails` seul donne le type, la remise
//! et le paquet gratuit (`subid`) à ajouter. Aucune date de fin n'y figure : `ends_at` reste vide.

use crate::{
    Found, PAUSE,
    http::{Fetch, FetchError, get_json},
    normalize,
};
use razzia_contracts::{
    offer::{FailureReason, Offer, OfferId, OfferKind, SourceId, StoreId},
    store::{Confirmation, StoreError},
};
use serde::Deserialize;
use std::collections::HashMap;

pub(crate) const SEARCH_URL: &str = "https://store.steampowered.com/search/results/?maxprice=free&specials=1&infinite=1&count=100&cc=FR&l=english";
/// Au-delà, on préfère rater une offre que marteler la boutique.
const MAX_APPS: usize = 30;

pub(crate) fn details_url(app_id: &str) -> String {
    format!("https://store.steampowered.com/api/appdetails?appids={app_id}&cc=FR&l=english")
}

#[derive(Deserialize)]
struct Search {
    total_count: u32,
    results_html: String,
}

#[derive(Deserialize)]
struct Details {
    success: bool,
    data: Option<App>,
}

#[derive(Deserialize)]
struct App {
    r#type: String,
    name: String,
    steam_appid: u64,
    header_image: Option<String>,
    price_overview: Option<Price>,
    #[serde(default)]
    package_groups: Vec<Group>,
    release_date: Release,
}

/// `final` garde le prix plein malgré une remise de 100 % : il n'est pas lu.
#[derive(Deserialize)]
struct Price {
    currency: String,
    initial: u32,
    discount_percent: u32,
}

#[derive(Deserialize)]
struct Group {
    is_recurring_subscription: String,
    subs: Vec<Sub>,
}

#[derive(Deserialize)]
struct Sub {
    packageid: u64,
    option_text: String,
    is_free_license: bool,
    price_in_cents_with_discount: i64,
}

#[derive(Deserialize)]
struct Release {
    coming_soon: bool,
}

impl App {
    fn evaluate(&self) -> Result<Offer, FailureReason> {
        let kept = FailureReason::NotFreeToKeep;
        // Un free-to-play permanent n'a pas de prix.
        let price = self.price_overview.as_ref().ok_or(kept)?;
        if self.r#type != "game" || price.discount_percent != 100 || self.release_date.coming_soon {
            return Err(kept);
        }
        let mut free = self
            .package_groups
            .iter()
            .filter(|g| g.is_recurring_subscription == "false")
            .flat_map(|g| &g.subs)
            .filter(|s| s.is_free_license && s.price_in_cents_with_discount == 0)
            .filter(|s| !self.is_temporary(&s.option_text));
        // Plusieurs paquets gratuits : impossible de savoir lequel garde le jeu.
        let (Some(sub), None) = (free.next(), free.next()) else {
            return Err(kept);
        };
        let original_price = normalize::price(price.initial, &price.currency).ok_or(kept)?;
        let app_id = self.steam_appid.to_string();
        Ok(Offer {
            id: OfferId::new(StoreId::Steam, &app_id),
            store: StoreId::Steam,
            kind: OfferKind::Game,
            title: normalize::title(&self.name).ok_or(FailureReason::StoreChanged)?,
            claim_ref: Some(sub.packageid.to_string()),
            page_url: normalize::page_url(StoreId::Steam, &app_id),
            product_ref: app_id,
            cover_url: self
                .header_image
                .as_deref()
                .and_then(|u| normalize::cover_url(StoreId::Steam, u)),
            original_price: Some(original_price),
            starts_at: None,
            ends_at: None,
            sources: vec![SourceId::SteamSearch],
        })
    }

    /// Le nom du jeu est retiré d'abord : il peut contenir un de ces mots.
    fn is_temporary(&self, package: &str) -> bool {
        normalize::has_word(
            &package.replace(&self.name, " "),
            &["weekend", "trial", "demo", "beta", "playtest"],
        )
    }
}

fn attribute<'a>(html: &'a str, name: &str) -> Option<&'a str> {
    let start = html.find(&format!("{name}=\""))? + name.len() + 2;
    html[start..].split('"').next()
}

/// `appid` des résultats affichés à -100 %. Les lots, qui portent plusieurs `appid`, sont ignorés.
fn free_apps(search: &Search) -> Result<Vec<String>, FetchError> {
    let rows: Vec<(&str, &str)> = search
        .results_html
        .split("<a ")
        .skip(1)
        .filter_map(|row| {
            Some((
                attribute(row, "data-ds-appid")?,
                attribute(row, "data-discount")?,
            ))
        })
        .collect();
    if rows.is_empty() && search.total_count > 0 {
        return Err(FetchError::Changed("résultats de recherche Steam"));
    }
    Ok(rows
        .into_iter()
        .filter(|(id, discount)| *discount == "100" && normalize::is_number(id))
        .map(|(id, _)| id.to_owned())
        .collect())
}

pub(crate) async fn search(http: &dyn Fetch) -> Result<Vec<String>, FetchError> {
    free_apps(&get_json(http, SEARCH_URL).await?)
}

/// `None` : produit retiré ou indisponible dans le pays.
async fn details(http: &dyn Fetch, app_id: &str) -> Result<Option<App>, FetchError> {
    let mut answer: HashMap<String, Details> = get_json(http, &details_url(app_id)).await?;
    match answer.remove(app_id) {
        Some(Details { success: false, .. }) => Ok(None),
        Some(Details {
            data: Some(app), ..
        }) if app.steam_appid.to_string() == app_id => Ok(Some(app)),
        _ => Err(FetchError::Changed("fiche Steam")),
    }
}

/// Vérifie les candidats un par un, et s'arrête au premier refus ou à la première coupure.
pub(crate) async fn check(http: &dyn Fetch, app_ids: &[String]) -> Found {
    let mut found = Found::default();
    for (i, app_id) in app_ids.iter().take(MAX_APPS).enumerate() {
        if i > 0 {
            tokio::time::sleep(PAUSE).await;
        }
        match details(http, app_id).await {
            Ok(Some(app)) => found.push(app.evaluate()),
            Ok(None) => {}
            Err(e) => {
                found.fail(e.into());
                if !matches!(e, FetchError::Changed(_)) {
                    break;
                }
            }
        }
    }
    found
}

pub(crate) async fn confirm(http: &dyn Fetch, offer: &Offer) -> Result<Confirmation, StoreError> {
    if !normalize::is_number(&offer.product_ref) {
        return Err(StoreError::Internal("appid invalide"));
    }
    let Some(app) = details(http, &offer.product_ref).await? else {
        return Ok(Confirmation::Rejected(FailureReason::Unavailable));
    };
    match app.evaluate() {
        Ok(fresh) => Ok(Confirmation::Confirmed(Box::new(fresh))),
        Err(FailureReason::StoreChanged) => Err(StoreError::StoreChanged {
            what: "fiche Steam",
        }),
        Err(reason) => Ok(Confirmation::Rejected(reason)),
    }
}
