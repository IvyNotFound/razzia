//! GOG giveaway, read from the sections of the home page.
//!
//! The displayed price stays paid during the giveaway: it only serves to know the original price
//! and to drop a permanently free game.

use crate::{
    Found,
    http::{Fetch, FetchError, get_json},
    normalize,
};
use chrono::{DateTime, Utc};
use razzia_contracts::{
    offer::{FailureReason, Offer, OfferId, OfferKind, SourceId, StoreId},
    store::{Confirmation, StoreError},
};
use serde::Deserialize;

pub(crate) const PAGE_URL: &str =
    "https://sections.gog.com/v1/pages/2f?countryCode=FR&locale=en-US&currencyCode=EUR";
/// Only one giveaway at a time in practice.
const MAX_SECTIONS: usize = 5;

pub(crate) fn section_url(id: &str) -> String {
    format!(
        "https://sections.gog.com/v1/pages/2f/sections/{id}?countryCode=FR&locale=en-US&currencyCode=EUR"
    )
}

#[derive(Deserialize)]
struct Page {
    sections: Vec<SectionRef>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SectionRef {
    section_id: String,
    section_type: String,
}

#[derive(Deserialize)]
struct Section {
    properties: Giveaway,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Giveaway {
    end_date: String,
    product: Product,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Product {
    id: String,
    title: String,
    slug: String,
    product_type: String,
    cover_vertical: Option<String>,
    cover_horizontal: Option<String>,
    price: Price,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Price {
    base_money: BaseMoney,
}

#[derive(Deserialize)]
struct BaseMoney {
    amount: String,
    currency: String,
}

impl Giveaway {
    fn evaluate(&self, now: DateTime<Utc>) -> Result<Offer, FailureReason> {
        let changed = FailureReason::StoreChanged;
        let end = normalize::utc(&self.end_date).ok_or(changed)?;
        if end <= now {
            return Err(FailureReason::Unavailable);
        }
        let product = &self.product;
        let base = &product.price.base_money;
        let base_price = normalize::cents(&base.amount).ok_or(changed)?;
        if product.product_type != "game" || base_price == 0 {
            return Err(FailureReason::NotFreeToKeep);
        }
        if !normalize::is_number(&product.id) || !normalize::is_slug(&product.slug) {
            return Err(changed);
        }
        Ok(Offer {
            id: OfferId::new(StoreId::Gog, &product.id),
            store: StoreId::Gog,
            kind: OfferKind::Game,
            title: normalize::title(&product.title).ok_or(changed)?,
            product_ref: product.id.clone(),
            claim_ref: None,
            page_url: normalize::page_url(StoreId::Gog, &product.slug),
            // The interface shows covers in 4:5.
            cover_url: [&product.cover_vertical, &product.cover_horizontal]
                .into_iter()
                .flatten()
                .find_map(|u| normalize::image_url(StoreId::Gog, u)),
            original_price: normalize::price(base_price, &base.currency),
            starts_at: None,
            ends_at: Some(end),
            sources: vec![SourceId::GogSections],
            base_game: None,
        })
    }
}

async fn section_ids(http: &dyn Fetch) -> Result<Vec<String>, FetchError> {
    let page: Page = get_json(http, PAGE_URL).await?;
    let ids: Vec<String> = page
        .sections
        .into_iter()
        .filter(|s| s.section_type == "GIVEAWAY_SECTION")
        .map(|s| s.section_id)
        .take(MAX_SECTIONS)
        .collect();
    if ids.iter().all(|id| normalize::is_slug(id)) {
        Ok(ids)
    } else {
        Err(FetchError::Changed("GOG section identifier"))
    }
}

async fn giveaway(http: &dyn Fetch, id: &str) -> Result<Giveaway, FetchError> {
    let section: Section = get_json(http, &section_url(id)).await?;
    Ok(section.properties)
}

pub(crate) async fn discover(http: &dyn Fetch, now: DateTime<Utc>) -> Found {
    let ids = match section_ids(http).await {
        Ok(ids) => ids,
        Err(e) => return Found::failed(e),
    };
    let mut found = Found::default();
    for id in ids {
        match giveaway(http, &id).await {
            Ok(giveaway) => found.push(giveaway.evaluate(now)),
            Err(e) => found.fail(e.into()),
        }
    }
    found
}

/// Any unreadable section makes the confirmation fail: it is then impossible to claim that the
/// announced giveaway is the only one.
pub(crate) async fn confirm(
    http: &dyn Fetch,
    offer: &Offer,
    now: DateTime<Utc>,
) -> Result<Confirmation, StoreError> {
    let mut wanted = None;
    let mut others = false;
    for id in section_ids(http).await? {
        let giveaway = giveaway(http, &id).await?;
        let result = giveaway.evaluate(now);
        if giveaway.product.id == offer.product_ref {
            wanted = Some(result);
        } else if result != Err(FailureReason::Unavailable) {
            others = true;
        }
    }
    Ok(match wanted {
        None => Confirmation::Rejected(FailureReason::Unavailable),
        Some(Err(FailureReason::StoreChanged)) => {
            return Err(StoreError::StoreChanged {
                what: "GOG giveaway section",
            });
        }
        Some(Err(reason)) => Confirmation::Rejected(reason),
        Some(Ok(_)) if others => Confirmation::Rejected(FailureReason::ProofMismatch),
        Some(Ok(fresh)) => Confirmation::Confirmed(Box::new(fresh)),
    })
}
