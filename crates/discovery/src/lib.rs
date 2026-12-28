//! Sources, normalization, cross-checking, "free to keep" filter. `discovery` lane.
//!
//! Each store alone decides what is free and to keep. GamerPower only points things out: without
//! the store's confirmation its entry is dropped, except on Epic, where it waits for the product
//! page to be read ([`Confirmation::NeedsStorePage`]).

mod details;
mod epic;
mod epic_catalog;
mod gamerpower;
mod genres;
mod gog;
mod http;
mod normalize;
mod steam;
#[cfg(test)]
mod tests;
mod text;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use gamerpower::Signal;
use http::{Client, Fetch, FetchError};
use razzia_contracts::{
    api::GameDetails,
    offer::{FailureReason, Offer, SourceId, StoreId},
    store::{Confirmation, Discovery, DiscoveryReport, SourceFailure, StoreError},
};
use std::time::Duration;

/// Between two requests of the same series.
const PAUSE: Duration = Duration::from_millis(500);

/// What a source gave, even in part.
#[derive(Default)]
struct Found {
    offers: Vec<Offer>,
    failure: Option<FailureReason>,
}

impl Found {
    fn failed(e: FetchError) -> Self {
        Self {
            offers: vec![],
            failure: Some(e.into()),
        }
    }

    /// Dropping an offer is normal; no longer being able to read it is a failure to report.
    fn push(&mut self, evaluated: Result<Offer, FailureReason>) {
        match evaluated {
            Ok(offer) => self.offers.push(offer),
            Err(FailureReason::StoreChanged) => self.fail(FailureReason::StoreChanged),
            Err(_) => {}
        }
    }

    fn fail(&mut self, reason: FailureReason) {
        self.failure.get_or_insert(reason);
    }
}

pub struct HttpDiscovery {
    http: Box<dyn Fetch>,
}

impl HttpDiscovery {
    pub fn new() -> Result<Self, StoreError> {
        let client = Client::new().map_err(|_| StoreError::Internal("HTTP client"))?;
        Ok(Self {
            http: Box::new(client),
        })
    }
}

#[async_trait]
impl Discovery for HttpDiscovery {
    async fn discover(&self, now: DateTime<Utc>, stores: &[StoreId]) -> DiscoveryReport {
        let http = &*self.http;
        let active = |store| stores.contains(&store);
        // A request that is not awaited never leaves.
        let (epic, gog, search, gamerpower) = tokio::join!(
            only_if(active(StoreId::Epic), epic::discover(http, now)),
            only_if(active(StoreId::Gog), gog::discover(http, now)),
            only_if(active(StoreId::Steam), steam::search(http, now)),
            only_if(!stores.is_empty(), gamerpower::signals(http, now, stores)),
        );

        let (epic, gog) = (epic.unwrap_or_default(), gog.unwrap_or_default());
        let (steam, gamerpower) = (search.unwrap_or_default(), gamerpower.unwrap_or_default());

        let (steam_signals, signals): (Vec<Signal>, Vec<Signal>) = gamerpower
            .found
            .into_iter()
            .partition(|s| s.store == StoreId::Steam);
        let mut unseen: Vec<String> = Vec::new();
        for signal in &steam_signals {
            let id = &signal.reference;
            if !steam.app_ids.contains(id) && !unseen.contains(id) {
                unseen.push(id.clone());
            }
        }
        // Refused or cut off: do not insist with the same service.
        if !matches!(
            steam.found.failure,
            None | Some(FailureReason::StoreChanged)
        ) {
            unseen.clear();
        }
        let mut signaled = steam::check(http, &unseen, now).await;
        for offer in &mut signaled.offers {
            offer.sources = vec![SourceId::GamerPower];
        }
        let steam_failure = steam.found.failure.or(signaled.failure);

        let mut offers = Vec::new();
        for offer in epic
            .offers
            .into_iter()
            .chain(gog.offers)
            .chain(steam.found.offers)
            .chain(signaled.offers)
        {
            add(&mut offers, offer);
        }
        for signal in signals.into_iter().chain(steam_signals) {
            cross_check(&mut offers, signal);
        }
        epic::complete(http, &mut offers).await;

        let failures: Vec<SourceFailure> = [
            (SourceId::EpicFeed, epic.failure),
            (SourceId::GogSections, gog.failure),
            (SourceId::SteamSearch, steam_failure),
            (SourceId::GamerPower, gamerpower.failure),
        ]
        .into_iter()
        .filter_map(|(source, reason)| {
            let reason = reason?;
            tracing::warn!(?source, ?reason, "source failed");
            Some(SourceFailure { source, reason })
        })
        .collect();
        tracing::info!(
            offers = offers.len(),
            failures = failures.len(),
            "search finished"
        );
        DiscoveryReport { offers, failures }
    }

    async fn details(&self, offer: &Offer, language: &str) -> Result<GameDetails, StoreError> {
        details::fetch(&*self.http, offer, language).await
    }

    async fn confirm(&self, offer: &Offer, now: DateTime<Utc>) -> Result<Confirmation, StoreError> {
        let http = &*self.http;
        let mut confirmation = match offer.store {
            StoreId::Epic => epic::confirm(http, offer, now).await?,
            StoreId::Gog => gog::confirm(http, offer, now).await?,
            StoreId::Steam => steam::confirm(http, offer, now).await?,
        };
        if let Confirmation::Confirmed(fresh) = &mut confirmation {
            merge_sources(fresh, &offer.sources);
        }
        Ok(confirmation)
    }
}

async fn only_if<T>(active: bool, request: impl Future<Output = T>) -> Option<T> {
    if active { Some(request.await) } else { None }
}

fn merge_sources(offer: &mut Offer, sources: &[SourceId]) {
    for source in sources {
        if !offer.sources.contains(source) {
            offer.sources.push(*source);
        }
    }
}

/// One offer per identifier; the first one seen keeps its data.
fn add(offers: &mut Vec<Offer>, offer: Offer) {
    match offers.iter_mut().find(|o| o.id == offer.id) {
        Some(known) => merge_sources(known, &offer.sources),
        None => offers.push(offer),
    }
}

/// Matches a GamerPower signal with an offer the store already gave.
fn cross_check(offers: &mut Vec<Offer>, signal: Signal) {
    let page = normalize::page_url(signal.store, &signal.reference);
    let title = signal.title.to_lowercase();
    let known = offers.iter_mut().find(|o| {
        o.store == signal.store
            // An Epic game can have two slugs: the title avoids a second offer, hence a second
            // claim.
            && (o.page_url == page || o.title.to_lowercase() == title)
    });
    match known {
        Some(offer) => merge_sources(offer, &[SourceId::GamerPower]),
        None if signal.store == StoreId::Epic => offers.push(signal.into_epic_offer()),
        // GOG and Steam: the store has already answered and does not confirm this signal.
        None => {}
    }
}
