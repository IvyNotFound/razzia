use async_trait::async_trait;
use razzia_contracts::{
    offer::{AccountId, ActionReason, Offer, StoreId},
    proof::FreeProof,
    store::*,
};
use std::{
    collections::HashSet,
    sync::{Mutex, MutexGuard},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Call {
    Session,
    Login,
    Logout,
    Inspect,
    Owns,
    Claim,
    FinalClick,
    Settle,
    OpenForUser,
}

/// Comportement de la fausse boutique. Tout est modifiable en cours de test.
#[derive(Debug, Clone)]
pub struct Script {
    pub session: Result<SessionStatus, StoreError>,
    pub login: Result<SessionStatus, StoreError>,
    /// `product_ref` possédés.
    pub owned: HashSet<String>,
    /// Remplace la réponse de `owns`, par exemple pour une coupure réseau.
    pub owns_error: Option<StoreError>,
    /// `None` : l'offre est confirmée telle quelle.
    pub inspect: Option<Result<Confirmation, StoreError>>,
    /// Lu « sur la page » juste avant le clic final.
    pub proof: FreeProof,
    pub before_click: Option<StoreError>,
    /// Le clic a eu lieu, puis la réponse se perd.
    pub after_click: Option<StoreError>,
    /// Faux : le clic réussit mais le jeu n'arrive jamais dans la bibliothèque.
    pub click_grants: bool,
    pub recovery: RecoveryData,
    pub settle: Result<(), StoreError>,
}

impl Default for Script {
    fn default() -> Self {
        Self {
            session: Ok(SessionStatus::Connected),
            login: Ok(SessionStatus::Connected),
            owned: HashSet::new(),
            owns_error: None,
            inspect: None,
            proof: FreeProof::Total {
                raw: Some("0,00 €".into()),
            },
            before_click: None,
            after_click: None,
            click_grants: true,
            recovery: RecoveryData::default(),
            settle: Ok(()),
        }
    }
}

pub struct FakeStore {
    id: StoreId,
    script: Mutex<Script>,
    calls: Mutex<Vec<Call>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl FakeStore {
    pub fn new(id: StoreId, script: Script) -> Self {
        Self {
            id,
            script: Mutex::new(script),
            calls: Mutex::default(),
        }
    }

    pub fn edit(&self, f: impl FnOnce(&mut Script)) {
        f(&mut lock(&self.script));
    }

    pub fn calls(&self) -> Vec<Call> {
        lock(&self.calls).clone()
    }

    /// Le nombre qui compte : combien de fois le bouton final a été actionné.
    pub fn final_clicks(&self) -> usize {
        self.calls()
            .iter()
            .filter(|c| **c == Call::FinalClick)
            .count()
    }

    fn enter(&self, call: Call) -> Script {
        lock(&self.calls).push(call);
        lock(&self.script).clone()
    }
}

#[async_trait]
impl Store for FakeStore {
    fn id(&self) -> StoreId {
        self.id
    }

    async fn session(&self, _: &AccountId) -> Result<SessionStatus, StoreError> {
        self.enter(Call::Session).session
    }

    async fn login(&self, _: &AccountId) -> Result<SessionStatus, StoreError> {
        let s = self.enter(Call::Login);
        if s.login == Ok(SessionStatus::Connected) {
            self.edit(|s| s.session = Ok(SessionStatus::Connected));
        }
        s.login
    }

    async fn logout(&self, _: &AccountId) -> Result<(), StoreError> {
        self.enter(Call::Logout);
        self.edit(|s| s.session = Ok(SessionStatus::Disconnected));
        Ok(())
    }

    async fn inspect(&self, _: &AccountId, offer: &Offer) -> Result<Confirmation, StoreError> {
        self.enter(Call::Inspect)
            .inspect
            .unwrap_or_else(|| Ok(Confirmation::Confirmed(Box::new(offer.clone()))))
    }

    async fn owns(&self, _: &AccountId, offer: &Offer) -> Result<Ownership, StoreError> {
        let s = self.enter(Call::Owns);
        match s.owns_error {
            Some(e) => Err(e),
            None if s.owned.contains(&offer.product_ref) => Ok(Ownership::Owned),
            None => Ok(Ownership::NotOwned),
        }
    }

    async fn claim(
        &self,
        _: &AccountId,
        offer: &Offer,
        guard: &dyn ClaimGuard,
    ) -> Result<ClaimOutcome, StoreError> {
        let s = self.enter(Call::Claim);
        if s.owned.contains(&offer.product_ref) {
            return Ok(ClaimOutcome::AlreadyOwned);
        }
        if let Some(e) = s.before_click {
            return Err(e);
        }
        if !s.recovery.toggles.is_empty()
            && let Err(refusal) = guard.save_recovery(&s.recovery).await
        {
            return Ok(ClaimOutcome::Stopped(refusal));
        }
        let _permit = match guard.authorize_final_click(&s.proof).await {
            Ok(permit) => permit,
            Err(refusal) => return Ok(ClaimOutcome::Stopped(refusal)),
        };
        lock(&self.calls).push(Call::FinalClick);
        if s.click_grants {
            self.edit(|s| {
                s.owned.insert(offer.product_ref.clone());
            });
        }
        match s.after_click {
            Some(e) => Err(e),
            None => Ok(ClaimOutcome::Clicked),
        }
    }

    async fn settle(&self, _: &AccountId, _: &RecoveryData) -> Result<(), StoreError> {
        self.enter(Call::Settle).settle
    }

    async fn open_for_user(
        &self,
        _: &AccountId,
        _: Option<&Offer>,
        _: Option<ActionReason>,
    ) -> Result<(), StoreError> {
        self.enter(Call::OpenForUser);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario;
    use razzia_contracts::offer::FailureReason;

    struct Guard(Result<(), Refusal>);

    #[async_trait]
    impl ClaimGuard for Guard {
        async fn authorize_final_click(&self, _: &FreeProof) -> Result<FinalClickPermit, Refusal> {
            self.0.map(|()| FinalClickPermit::after_commit())
        }
        async fn save_recovery(&self, _: &RecoveryData) -> Result<(), Refusal> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn a_refusal_never_clicks() {
        let store = FakeStore::new(StoreId::Epic, Script::default());
        for refusal in [
            Refusal::DryRun,
            Refusal::AlreadyClicked,
            Refusal::NotFree(FailureReason::TotalNotZero),
        ] {
            let out = store
                .claim(
                    &AccountId::default(),
                    &scenario::offer(StoreId::Epic, "a"),
                    &Guard(Err(refusal)),
                )
                .await;
            assert_eq!(out, Ok(ClaimOutcome::Stopped(refusal)));
        }
        assert_eq!(store.final_clicks(), 0);
    }

    #[tokio::test]
    async fn a_permit_clicks_once_and_grants_the_game() {
        let store = FakeStore::new(StoreId::Epic, Script::default());
        let (account, offer) = (AccountId::default(), scenario::offer(StoreId::Epic, "a"));
        assert_eq!(
            store.claim(&account, &offer, &Guard(Ok(()))).await,
            Ok(ClaimOutcome::Clicked)
        );
        assert_eq!(store.owns(&account, &offer).await, Ok(Ownership::Owned));
        assert_eq!(
            store.claim(&account, &offer, &Guard(Ok(()))).await,
            Ok(ClaimOutcome::AlreadyOwned)
        );
        assert_eq!(store.final_clicks(), 1);
    }
}
