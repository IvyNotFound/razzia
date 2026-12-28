//! Essai réel, en lecture seule : `cargo run -p razzia-discovery --example live`.
//!
//! Interroge les sources publiques sans compte, affiche les offres, la réponse de `confirm` puis la
//! fiche. Langue de la fiche en argument, `fr` par défaut ; un `appid` Steam peut suivre, puisque
//! Steam offre rarement un jeu.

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
        "{} : {} offre(s), {} source(s) en échec",
        now.format("%Y-%m-%d %H:%M UTC"),
        report.offers.len(),
        report.failures.len()
    );
    for failure in &report.failures {
        println!("  échec {:?} : {:?}", failure.source, failure.reason);
    }
    for offer in &report.offers {
        println!("\n{} [{:?}] {}", offer.id, offer.kind, offer.title);
        println!("  page     {}", offer.page_url);
        println!("  jaquette {}", offer.cover_url.as_deref().unwrap_or("?"));
        println!("  ajout    {}", offer.claim_ref.as_deref().unwrap_or("?"));
        if let Some(base) = &offer.base_game {
            let price = match base.is_free {
                Some(true) => "gratuit",
                Some(false) => "payant",
                None => "prix inconnu",
            };
            println!("  DLC de   {} ({}), {price}", base.title, base.product_ref);
        }
        println!("  sources  {:?}", offer.sources);
        println!(
            "  période  {} → {}",
            offer.starts_at.map_or("?".into(), |d| d.to_rfc3339()),
            offer.ends_at.map_or("?".into(), |d| d.to_rfc3339())
        );
        println!(
            "  prix     {}",
            offer
                .original_price
                .as_ref()
                .map_or("?".into(), |p| format!(
                    "{} centimes {}",
                    p.minor, p.currency
                ))
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
        let answer = match discovery.confirm(offer, Utc::now()).await {
            Ok(Confirmation::Confirmed(o)) => format!("Confirmed, claim_ref {:?}", o.claim_ref),
            Ok(other) => format!("{other:?}"),
            Err(e) => format!("erreur : {e}"),
        };
        println!("  confirm  {answer}");
        sheet(&discovery, offer, &language).await;
    }
    if let Some(app_id) = args.next() {
        println!("\nsteam:{app_id}, fiche seule");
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
                "  fiche    {} | {:?} | {:?} / {:?} | {:?} | {:?}",
                d.title, d.language, d.developer, d.publisher, d.released, d.genres
            );
            println!("           codes {:?}", d.genre_codes);
            println!("           vidéo {:?}", d.trailer);
            println!(
                "           {} captures, {}",
                d.screenshots.len(),
                d.screenshots.first().map_or("aucune", |s| s)
            );
            println!("           {} caractères :", text.chars().count());
            for line in text.lines().take(12) {
                println!("           > {line}");
            }
        }
        Err(e) => println!("  fiche    erreur : {e}"),
    }
}
