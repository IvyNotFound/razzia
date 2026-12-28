use crate::{
    clock::Clock,
    db::{ClickCommit, Db},
};
use async_trait::async_trait;
use razzia_contracts::{offer::Offer, policy::ClickPolicy, proof::FreeProof, store::*};

/// The only place in the project that issues a [`FinalClickPermit`]. Lives as long as an attempt.
pub(crate) struct Guard<'a> {
    pub db: &'a Db,
    pub clock: &'a dyn Clock,
    pub policy: ClickPolicy,
    pub attempt: i64,
    /// The offer as confirmed, read back from the database at the start of the attempt.
    pub offer: &'a Offer,
    /// False as soon as a pause, a shutdown, a network cut or a mode change happens.
    pub allowed: &'a (dyn Fn() -> bool + Send + Sync),
}

#[async_trait]
impl ClaimGuard for Guard<'_> {
    async fn authorize_final_click(&self, proof: &FreeProof) -> Result<FinalClickPermit, Refusal> {
        if !(self.allowed)() {
            return Err(Refusal::Cancelled);
        }
        let now = self.clock.now();
        // Checked before the lock: a simulation thus reports a refused proof.
        proof.verify(self.offer, now).map_err(Refusal::NotFree)?;
        let clicked_before = self.db.clicked_before(self.attempt).map_err(|e| {
            tracing::error!("final click refused, read failed: {e}");
            Refusal::NotRecorded
        })?;
        if !self.policy.allows(&self.offer.id, clicked_before) {
            if let Err(e) = self.db.save_proof(self.attempt, proof) {
                tracing::warn!("simulation proof not recorded: {e}");
            }
            return Err(Refusal::DryRun);
        }
        match self.db.commit_click(self.attempt, proof, now) {
            Ok(ClickCommit::Committed) => Ok(FinalClickPermit::after_commit()),
            Ok(ClickCommit::AlreadyClicked) => Err(Refusal::AlreadyClicked),
            Err(e) => {
                tracing::error!("final click refused, write failed: {e}");
                Err(Refusal::NotRecorded)
            }
        }
    }

    async fn save_recovery(&self, data: &RecoveryData) -> Result<(), Refusal> {
        self.db.save_recovery(self.attempt, data).map_err(|e| {
            tracing::error!("recovery data not recorded: {e}");
            Refusal::NotRecorded
        })
    }
}
