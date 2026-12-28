//! Real run, read-only: `cargo run -p razzia-discovery --example live`.
//!
//! Queries the public sources without an account, prints the offers, the answer of `confirm`, then
//! the sheet. Language of the sheet as an argument, `fr` by default; a Steam `appid` can follow,
//! since Steam rarely gives away a game.

use chrono::Utc;
use razzia_contracts::{
    offer::{Offer, OfferId, OfferKind, StoreId},
    store::{Confirmation, Discovery},
};
use razzia_discovery::HttpDiscovery;
use std::time::Duration;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let language = args.next().unwrap_or_else(|| "fr".into());
    let discovery = HttpDiscovery::new()?;
    let now = Utc::now();
    let report = discovery.discover(now, &StoreId::ALL).await;
    println!(
        "{}: {} offer(s), {} failed source(s)",
        now.format("%Y-%m-%d %H:%M UTC"),
        report.offers.len(),
        report.failures.len()
    );
    for failure in &report.failures {
        println!("  failed {:?}: {:?}", failure.source, failure.reason);
    }
    for offer in &report.offers {
        println!("\n{} [{:?}] {}", offer.id, offer.kind, offer.title);
        println!("  page     {}", offer.page_url);
        println!("  cover    {}", offer.cover_url.as_deref().unwrap_or("?"));
        println!("  claim    {}", offer.claim_ref.as_deref().unwrap_or("?"));
        if let Some(base) = &offer.base_game {
            let price = match base.is_free {
                Some(true) => "free",
                Some(false) => "paid",
                None => "unknown price",
            };
            println!("  DLC of   {} ({}), {price}", base.title, base.product_ref);
        }
        println!("  sources  {:?}", offer.sources);
        println!(
            "  period   {} → {}",
            offer.starts_at.map_or("?".into(), |d| d.to_rfc3339()),
            offer.ends_at.map_or("?".into(), |d| d.to_rfc3339())
        );
        println!(
            "  price    {}",
            offer
                .original_price
                .as_ref()
                .map_or("?".into(), |p| format!("{} cents {}", p.minor, p.currency))
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
        let answer = match discovery.confirm(offer, Utc::now()).await {
            Ok(Confirmation::Confirmed(o)) => format!("Confirmed, claim_ref {:?}", o.claim_ref),
            Ok(other) => format!("{other:?}"),
            Err(e) => format!("error: {e}"),
        };
        println!("  confirm  {answer}");
        sheet(&discovery, offer, &language).await;
    }
    if let Some(app_id) = args.next() {
        println!("\nsteam:{app_id}, sheet only");
        let offer = Offer {
            id: OfferId::new(StoreId::Steam, &app_id),
            store: StoreId::Steam,
            kind: OfferKind::Game,
            title: "?".into(),
            product_ref: app_id,
            claim_ref: None,
            page_url: String::new(),
            cover_url: None,
            original_price: None,
            starts_at: None,
            ends_at: None,
            sources: vec![],
            base_game: None,
        };
        sheet(&discovery, &offer, &language).await;
    }
    Ok(())
}

async fn sheet(discovery: &HttpDiscovery, offer: &Offer, language: &str) {
    tokio::time::sleep(Duration::from_millis(500)).await;
    match discovery.details(offer, language).await {
        Ok(d) => {
            let text = d.description.unwrap_or_default();
            println!(
                "  sheet    {} | {:?} | {:?} / {:?} | {:?} | {:?}",
                d.title, d.language, d.developer, d.publisher, d.released, d.genres
            );
            println!("           codes {:?}", d.genre_codes);
            println!("           video {:?}", d.trailer);
            println!(
                "           {} screenshots, {}",
                d.screenshots.len(),
                d.screenshots.first().map_or("none", |s| s)
            );
            println!("           {} characters:", text.chars().count());
            for line in text.lines().take(12) {
                println!("           > {line}");
            }
        }
        Err(e) => println!("  sheet    error: {e}"),
    }
}
