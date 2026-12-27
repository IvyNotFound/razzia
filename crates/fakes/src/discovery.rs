use async_trait::async_trait;
use chrono::{DateTime, Utc};
use razzia_contracts::{offer::Offer, store::*};
use std::sync::Mutex;

/// Renvoie ce qu'on lui donne, et confirme tout sauf consigne contraire.
#[derive(Default)]
pub struct FakeDiscovery {
    pub report: Mutex<DiscoveryReport>,
    pub confirmation: Mutex<Option<Result<Confirmation, StoreError>>>,
}

#[async_trait]
impl Discovery for FakeDiscovery {
    async fn discover(&self, _: DateTime<Utc>) -> DiscoveryReport {
        self.report
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    async fn confirm(&self, offer: &Offer, _: DateTime<Utc>) -> Result<Confirmation, StoreError> {
        self.confirmation
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| Ok(Confirmation::Confirmed(Box::new(offer.clone()))))
    }
}
