//! Essai réel, en lecture seule : `cargo run -p razzia-discovery --example live`.
//!
//! Interroge les sources publiques sans compte, affiche les offres puis la réponse de `confirm`.

use chrono::Utc;
use razzia_contracts::{
    offer::StoreId,
    store::{Confirmation, Discovery},
};
use razzia_discovery::HttpDiscovery;
use std::time::Duration;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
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
    }
    Ok(())
}
