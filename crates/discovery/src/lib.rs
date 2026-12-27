//! Sources, normalisation, recoupement, filtre « à conserver ». Lane `discovery`.
//!
//! Chaque boutique décide seule de ce qui est gratuit et à conserver. GamerPower ne fait que
//! signaler : sans confirmation de la boutique, son entrée disparaît, sauf sur Epic où elle
//! attend la lecture de la page produit ([`Confirmation::NeedsStorePage`]).

mod epic;
mod gamerpower;
mod gog;
mod http;
mod normalize;
mod steam;
#[cfg(test)]
mod tests;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use gamerpower::Signal;
use http::{Client, Fetch, FetchError};
use razzia_contracts::{
    offer::{FailureReason, Offer, SourceId, StoreId},
    store::{Confirmation, Discovery, DiscoveryReport, SourceFailure, StoreError},
};
use std::time::Duration;

/// Entre deux requêtes d'une même série.
const PAUSE: Duration = Duration::from_millis(500);

/// Ce qu'une source a donné, même en partie.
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

    /// Écarter une offre est normal ; ne plus savoir la lire est une panne à signaler.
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
        let client = Client::new().map_err(|_| StoreError::Internal("client HTTP"))?;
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
        // Une requête non attendue ne part jamais.
        let (epic, gog, search, gamerpower) = tokio::join!(
            only_if(active(StoreId::Epic), epic::discover(http, now)),
            only_if(active(StoreId::Gog), gog::discover(http, now)),
            only_if(active(StoreId::Steam), steam::search(http)),
            only_if(!stores.is_empty(), gamerpower::signals(http, now, stores)),
        );

        let (mut app_ids, mut steam_failure) = match search {
            Some(Ok(ids)) => (ids, None),
            Some(Err(e)) => (vec![], Some(e.into())),
            None => (vec![], None),
        };
        let (epic, gog) = (epic.unwrap_or_default(), gog.unwrap_or_default());
        let gamerpower = gamerpower.unwrap_or_default();
        let from_search = app_ids.clone();
        let (steam_signals, signals): (Vec<Signal>, Vec<Signal>) = gamerpower
            .found
            .into_iter()
            .partition(|s| s.store == StoreId::Steam);
        app_ids.extend(steam_signals.iter().map(|s| s.reference.clone()));
        let mut seen = std::collections::HashSet::new();
        app_ids.retain(|id| seen.insert(id.clone()));
        let mut steam = steam::check(http, &app_ids).await;
        steam_failure = steam_failure.or(steam.failure);
        for offer in &mut steam.offers {
            let signaled = steam_signals
                .iter()
                .any(|s| s.reference == offer.product_ref);
            offer.sources = match (from_search.contains(&offer.product_ref), signaled) {
                (true, true) => vec![SourceId::SteamSearch, SourceId::GamerPower],
                (false, _) => vec![SourceId::GamerPower],
                (true, false) => vec![SourceId::SteamSearch],
            };
        }

        let mut offers = Vec::new();
        for offer in epic
            .offers
            .into_iter()
            .chain(gog.offers)
            .chain(steam.offers)
        {
            add(&mut offers, offer);
        }
        for signal in signals {
            cross_check(&mut offers, signal);
        }

        let failures: Vec<SourceFailure> = [
            (SourceId::EpicFeed, epic.failure),
            (SourceId::GogSections, gog.failure),
            (SourceId::SteamSearch, steam_failure),
            (SourceId::GamerPower, gamerpower.failure),
        ]
        .into_iter()
        .filter_map(|(source, reason)| {
            let reason = reason?;
            tracing::warn!(?source, ?reason, "source en échec");
            Some(SourceFailure { source, reason })
        })
        .collect();
        tracing::info!(
            offers = offers.len(),
            failures = failures.len(),
            "recherche terminée"
        );
        DiscoveryReport { offers, failures }
    }

    async fn confirm(&self, offer: &Offer, now: DateTime<Utc>) -> Result<Confirmation, StoreError> {
        let http = &*self.http;
        let mut confirmation = match offer.store {
            StoreId::Epic => epic::confirm(http, offer, now).await?,
            StoreId::Gog => gog::confirm(http, offer, now).await?,
            StoreId::Steam => steam::confirm(http, offer).await?,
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

/// Une seule offre par identifiant ; la première vue garde ses données.
fn add(offers: &mut Vec<Offer>, offer: Offer) {
    match offers.iter_mut().find(|o| o.id == offer.id) {
        Some(known) => merge_sources(known, &offer.sources),
        None => offers.push(offer),
    }
}

/// Rapproche un signal GamerPower d'une offre déjà donnée par la boutique.
fn cross_check(offers: &mut Vec<Offer>, signal: Signal) {
    let page = normalize::page_url(signal.store, &signal.reference);
    let title = signal.title.to_lowercase();
    let known = offers.iter_mut().find(|o| {
        o.store == signal.store
            // Un jeu Epic peut avoir deux slugs : le titre évite une deuxième offre, donc un
            // deuxième ajout.
            && (o.page_url == page || o.title.to_lowercase() == title)
    });
    match known {
        Some(offer) => merge_sources(offer, &[SourceId::GamerPower]),
        None if signal.store == StoreId::Epic => offers.push(signal.into_epic_offer()),
        // GOG : le cadeau est toujours annoncé par ses sections. Absent, il n'existe pas.
        None => {}
    }
}
