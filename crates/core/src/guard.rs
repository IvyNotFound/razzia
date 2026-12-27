use crate::{
    clock::Clock,
    db::{ClickCommit, Db},
};
use async_trait::async_trait;
use razzia_contracts::{offer::Offer, policy::ClickPolicy, proof::FreeProof, store::*};

/// Seul endroit du projet qui délivre un [`FinalClickPermit`]. Vit le temps d'une tentative.
pub(crate) struct Guard<'a> {
    pub db: &'a Db,
    pub clock: &'a dyn Clock,
    pub policy: ClickPolicy,
    pub attempt: i64,
    /// L'offre telle que confirmée, relue en base au début de la tentative.
    pub offer: &'a Offer,
    /// Faux dès qu'une pause, un arrêt, une coupure ou un changement de mode survient.
    pub allowed: &'a (dyn Fn() -> bool + Send + Sync),
}

#[async_trait]
impl ClaimGuard for Guard<'_> {
    async fn authorize_final_click(&self, proof: &FreeProof) -> Result<FinalClickPermit, Refusal> {
        if !(self.allowed)() {
            return Err(Refusal::Cancelled);
        }
        let now = self.clock.now();
        // Vérifié avant le verrou : une simulation signale ainsi une preuve refusée.
        proof.verify(self.offer, now).map_err(Refusal::NotFree)?;
        let clicked_before = self.db.clicked_before(self.attempt).map_err(|e| {
            tracing::error!("clic final refusé, lecture impossible : {e}");
            Refusal::NotRecorded
        })?;
        if !self.policy.allows(&self.offer.id, clicked_before) {
            if let Err(e) = self.db.save_proof(self.attempt, proof) {
                tracing::warn!("preuve de simulation non enregistrée : {e}");
            }
            return Err(Refusal::DryRun);
        }
        match self.db.commit_click(self.attempt, proof, now) {
            Ok(ClickCommit::Committed) => Ok(FinalClickPermit::after_commit()),
            Ok(ClickCommit::AlreadyClicked) => Err(Refusal::AlreadyClicked),
            Err(e) => {
                tracing::error!("clic final refusé, écriture impossible : {e}");
                Err(Refusal::NotRecorded)
            }
        }
    }

    async fn save_recovery(&self, data: &RecoveryData) -> Result<(), Refusal> {
        self.db.save_recovery(self.attempt, data).map_err(|e| {
            tracing::error!("données de reprise non enregistrées : {e}");
            Refusal::NotRecorded
        })
    }
}
