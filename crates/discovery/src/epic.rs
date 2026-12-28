//! Official feed of the games Epic gives away.
//!
//! Three kinds of entry:
//! - a real product (`BASE_GAME`), with its price and identifiers;
//! - an edition or a bundle (`EDITION`, `BUNDLE`), which the product page must confirm;
//! - during the holidays, a **generic slot** (`OTHERS`, price 0, Epic test account) linked to the
//!   game by `productSlug` only. Its identifiers are not those of the game: they are never used as
//!   `claim_ref`, and the product page must confirm.

use crate::{
    Found, epic_catalog,
    http::{Fetch, FetchError, get_json},
    normalize,
};
use chrono::{DateTime, Utc};
use razzia_contracts::{
    offer::{FailureReason, Offer, OfferId, OfferKind, SourceId, StoreId},
    store::{Confirmation, StoreError},
};
use serde::Deserialize;
use serde_json::Value;

pub(crate) const FEED_URL: &str = "https://store-site-backend-static.ak.epicgames.com/freeGamesPromotions?locale=fr&country=FR&allowCountries=FR";
const FREE_GAMES_PAGE: &str = "https://store.epicgames.com/free-games";

#[derive(Deserialize)]
struct Feed {
    data: Data,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Data {
    catalog: Catalog,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Catalog {
    search_store: SearchStore,
}

#[derive(Deserialize)]
struct SearchStore {
    /// Read one by one: an unexpected entry does not lose the others.
    elements: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Element {
    title: String,
    id: String,
    namespace: String,
    offer_type: String,
    is_code_redemption_only: Option<bool>,
    product_slug: Option<String>,
    url_slug: Option<String>,
    #[serde(default)]
    key_images: Vec<Image>,
    #[serde(default)]
    categories: Vec<Category>,
    offer_mappings: Option<Vec<Mapping>>,
    catalog_ns: Option<Namespace>,
    price: Price,
    promotions: Option<Promotions>,
}

#[derive(Deserialize)]
pub(crate) struct Image {
    pub r#type: String,
    pub url: String,
}

#[derive(Deserialize)]
struct Category {
    path: String,
}

#[derive(Deserialize)]
struct Namespace {
    mappings: Option<Vec<Mapping>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mapping {
    page_slug: String,
    page_type: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Price {
    total_price: TotalPrice,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TotalPrice {
    discount_price: u32,
    original_price: u32,
    currency_code: String,
    currency_info: CurrencyInfo,
}

#[derive(Deserialize)]
struct CurrencyInfo {
    decimals: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Promotions {
    promotional_offers: Vec<PromotionGroup>,
    upcoming_promotional_offers: Vec<PromotionGroup>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PromotionGroup {
    promotional_offers: Vec<Promotion>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Promotion {
    start_date: Option<String>,
    end_date: Option<String>,
    discount_setting: DiscountSetting,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiscountSetting {
    discount_type: String,
    /// Share of the price left to pay: 0 means free.
    discount_percentage: u32,
}

fn product_home(mappings: Option<&Vec<Mapping>>) -> Option<&str> {
    mappings?
        .iter()
        .find(|m| m.page_type == "productHome")
        .map(|m| m.page_slug.as_str())
}

/// The interface shows covers in 4:5.
pub(crate) fn cover(images: &[Image]) -> Option<String> {
    ["OfferImageTall", "OfferImageWide", "DieselStoreFrontWide"]
        .iter()
        .filter_map(|kind| images.iter().find(|i| i.r#type == *kind))
        .find_map(|i| normalize::image_url(StoreId::Epic, &i.url))
}

impl Element {
    /// Slug of the product page. A "Mystery Game" has `productSlug: "[]"`.
    fn slug(&self) -> Option<&str> {
        let namespace = self.catalog_ns.as_ref().and_then(|n| n.mappings.as_ref());
        let product = self.product_slug.as_deref();
        [
            product_home(self.offer_mappings.as_ref()),
            product_home(namespace),
            product.map(|s| s.strip_suffix("/home").unwrap_or(s)),
        ]
        .into_iter()
        .flatten()
        .find(|s| normalize::is_slug(s))
    }

    /// Current free period, otherwise the next one.
    fn free_window(
        &self,
        now: DateTime<Utc>,
    ) -> Result<(DateTime<Utc>, DateTime<Utc>), FailureReason> {
        let promotions = self.promotions.as_ref().ok_or(FailureReason::Unavailable)?;
        let free = promotions
            .promotional_offers
            .iter()
            .chain(&promotions.upcoming_promotional_offers)
            .flat_map(|g| &g.promotional_offers)
            .filter(|p| {
                p.discount_setting.discount_type == "PERCENTAGE"
                    && p.discount_setting.discount_percentage == 0
            });
        let mut best = None;
        for promotion in free {
            let date = |raw: &Option<String>| raw.as_deref().and_then(normalize::utc);
            let (Some(start), Some(end)) = (date(&promotion.start_date), date(&promotion.end_date))
            else {
                return Err(FailureReason::StoreChanged);
            };
            if now < end && start < end && best.is_none_or(|(s, _)| start < s) {
                best = Some((start, end));
            }
        }
        best.ok_or(FailureReason::Unavailable)
    }

    fn evaluate(&self, now: DateTime<Utc>) -> Result<Offer, FailureReason> {
        let (start, end) = self.free_window(now)?;
        let price = &self.price.total_price;
        let slot =
            self.offer_type == "OTHERS" && self.categories.iter().any(|c| c.path == "freegames");
        // A zero original price means a permanently free game.
        let paid = price.original_price > 0;
        let game = paid && self.offer_type == "BASE_GAME";
        // The feed does not say whether the edition or bundle contains the game: the product page
        // will settle it.
        let pack = paid && matches!(self.offer_type.as_str(), "EDITION" | "BUNDLE");
        if !slot && !game && !pack {
            return Err(FailureReason::NotFreeToKeep);
        }
        let title = normalize::title(&self.title).ok_or(FailureReason::StoreChanged)?;
        let announced_later = title.to_lowercase().starts_with("mystery game");
        let slug = self.slug().filter(|_| !(slot && announced_later));

        let (kind, product_ref, page_url) = match slug {
            Some(slug) => (
                OfferKind::Game,
                slug,
                normalize::page_url(StoreId::Epic, slug),
            ),
            None if slot => (
                OfferKind::Mystery,
                self.url_slug
                    .as_deref()
                    .filter(|s| normalize::is_slug(s))
                    .ok_or(FailureReason::StoreChanged)?,
                FREE_GAMES_PAGE.to_owned(),
            ),
            None => return Err(FailureReason::StoreChanged),
        };

        let is_id = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric());
        let claimable = game
            && start <= now
            && price.discount_price == 0
            && self.is_code_redemption_only == Some(false)
            && is_id(&self.namespace)
            && is_id(&self.id);

        Ok(Offer {
            id: OfferId::new(StoreId::Epic, product_ref),
            store: StoreId::Epic,
            kind,
            title,
            product_ref: product_ref.to_owned(),
            claim_ref: claimable.then(|| format!("{}-{}", self.namespace, self.id)),
            page_url,
            cover_url: cover(&self.key_images),
            original_price: (price.currency_info.decimals == 2)
                .then(|| normalize::price(price.original_price, &price.currency_code))
                .flatten(),
            starts_at: Some(start),
            ends_at: Some(end),
            sources: vec![SourceId::EpicFeed],
            base_game: None,
        })
    }
}

async fn elements(http: &dyn Fetch) -> Result<impl Iterator<Item = Option<Element>>, FetchError> {
    let feed: Feed = get_json(http, FEED_URL).await?;
    let elements = feed.data.catalog.search_store.elements;
    Ok(elements
        .into_iter()
        .map(|value| serde_json::from_value(value).ok()))
}

/// Current and upcoming offers.
pub(crate) async fn discover(http: &dyn Fetch, now: DateTime<Utc>) -> Found {
    let elements = match elements(http).await {
        Ok(elements) => elements,
        Err(e) => return Found::failed(e),
    };
    let mut found = Found::default();
    for element in elements {
        found.push(match element {
            Some(element) => element.evaluate(now),
            None => Err(FailureReason::StoreChanged),
        });
    }
    found
}

/// Cover and real identifiers of the offers only GamerPower saw. The catalog does not say they are
/// free: the product page must still confirm.
pub(crate) async fn complete(http: &dyn Fetch, offers: &mut [Offer]) {
    let mut unseen: Vec<&mut Offer> = offers
        .iter_mut()
        .filter(|o| o.store == StoreId::Epic && o.sources == [SourceId::GamerPower])
        .collect();
    let slugs: Vec<String> = unseen.iter().map(|o| o.product_ref.clone()).collect();
    match epic_catalog::products(http, &slugs).await {
        Ok(mut products) => {
            for offer in &mut unseen {
                if let Some(product) = products.remove(&offer.product_ref) {
                    offer.claim_ref = Some(format!("{}-{}", product.sandbox, product.offer));
                    offer.cover_url = product.cover;
                }
            }
        }
        // The offers are still good without an image: this is not a failed source.
        Err(e) => tracing::warn!(?e, "Epic catalog unreadable"),
    }
}

pub(crate) async fn confirm(
    http: &dyn Fetch,
    offer: &Offer,
    now: DateTime<Utc>,
) -> Result<Confirmation, StoreError> {
    if offer.kind == OfferKind::Mystery {
        return Ok(Confirmation::Rejected(FailureReason::Unavailable));
    }
    let listed = elements(http)
        .await?
        .flatten()
        .find(|e| e.slug() == Some(offer.product_ref.as_str()));
    let Some(element) = listed else {
        // Outside the official feed, only the product page can answer.
        return Ok(if offer.ends_at.is_some_and(|end| end <= now) {
            Confirmation::Rejected(FailureReason::Unavailable)
        } else {
            Confirmation::NeedsStorePage
        });
    };
    Ok(match element.evaluate(now) {
        Ok(fresh) if !fresh.is_live(now) || fresh.kind == OfferKind::Mystery => {
            Confirmation::Rejected(FailureReason::Unavailable)
        }
        Ok(fresh) if fresh.claim_ref.is_some() => Confirmation::Confirmed(Box::new(fresh)),
        Ok(_) => Confirmation::NeedsStorePage,
        Err(FailureReason::StoreChanged) => {
            return Err(StoreError::StoreChanged {
                what: "Epic feed offer",
            });
        }
        Err(reason) => Confirmation::Rejected(reason),
    })
}
