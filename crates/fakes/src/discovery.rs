use async_trait::async_trait;
use chrono::{DateTime, Utc};
use razzia_contracts::{
    offer::{Offer, StoreId},
    store::*,
};
use std::sync::Mutex;

/// Renvoie ce qu'on lui donne, et confirme tout sauf consigne contraire.
#[derive(Default)]
pub struct FakeDiscovery {
    pub report: Mutex<DiscoveryReport>,
    pub confirmation: Mutex<Option<Result<Confirmation, StoreError>>>,
    /// Boutiques demandées à chaque appel de `discover`.
    pub asked: Mutex<Vec<Vec<StoreId>>>,
}

#[async_trait]
impl Discovery for FakeDiscovery {
    async fn discover(&self, _: DateTime<Utc>, stores: &[StoreId]) -> DiscoveryReport {
        self.asked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(stores.to_vec());
        let mut report = self
            .report
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        report.offers.retain(|o| stores.contains(&o.store));
        report
    }

    async fn confirm(&self, offer: &Offer, _: DateTime<Utc>) -> Result<Confirmation, StoreError> {
        self.confirmation
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| Ok(Confirmation::Confirmed(Box::new(offer.clone()))))
    }
}
