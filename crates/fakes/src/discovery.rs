use crate::{details, lock};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use razzia_contracts::{
    api::GameDetails,
    offer::{Offer, OfferId, StoreId},
    store::*,
};
use std::{sync::Mutex, time::Duration};

/// Renvoie ce qu'on lui donne, et confirme tout sauf consigne contraire.
#[derive(Default)]
pub struct FakeDiscovery {
    pub report: Mutex<DiscoveryReport>,
    pub confirmation: Mutex<Option<Result<Confirmation, StoreError>>>,
    /// Boutiques demandées à chaque appel de `discover`.
    pub asked: Mutex<Vec<Vec<StoreId>>>,
    /// Réponse de `details`. `None` : fiche complète fictive.
    pub details: Mutex<Option<Result<GameDetails, StoreError>>>,
    /// Durée de `details`.
    pub details_delay: Mutex<Duration>,
    /// Offre et langue de chaque appel de `details`.
    pub details_asked: Mutex<Vec<(OfferId, String)>>,
}

#[async_trait]
impl Discovery for FakeDiscovery {
    async fn discover(&self, _: DateTime<Utc>, stores: &[StoreId]) -> DiscoveryReport {
        lock(&self.asked).push(stores.to_vec());
        let mut report = lock(&self.report).clone();
        report.offers.retain(|o| stores.contains(&o.store));
        report
    }

    async fn details(&self, offer: &Offer, language: &str) -> Result<GameDetails, StoreError> {
        lock(&self.details_asked).push((offer.id.clone(), language.into()));
        let delay = *lock(&self.details_delay);
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        let details = lock(&self.details).clone();
        details.unwrap_or_else(|| Ok(details::full(&offer.id, &offer.title, language)))
    }

    async fn confirm(&self, offer: &Offer, _: DateTime<Utc>) -> Result<Confirmation, StoreError> {
        lock(&self.confirmation)
            .clone()
            .unwrap_or_else(|| Ok(Confirmation::Confirmed(Box::new(offer.clone()))))
    }
}
