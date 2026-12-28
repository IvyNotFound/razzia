use crate::{
    api::GameDetails,
    money::Money,
    offer::{AccountId, ActionReason, FailureReason, Offer, SourceId, StoreId},
    proof::FreeProof,
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionStatus {
    Connected,
    Disconnected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ownership {
    Owned,
    NotOwned,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StoreError {
    #[error("network unavailable")]
    Network,
    #[error("action required: {0:?}")]
    Action(ActionReason),
    /// `what` names the missing landmark ("final button"), never the content of the page.
    #[error("unexpected page: {what}")]
    StoreChanged { what: &'static str },
    #[error("closed by the user")]
    ClosedByUser,
    /// Returned by [`Store::login`]: Google sometimes refuses webviews. Do not work around it.
    #[error("login refused by the identity provider")]
    LoginRefused,
    #[error("internal error: {0}")]
    Internal(&'static str),
}

/// Check of an offer with the store, before any attempt to claim it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirmation {
    /// Completed offer (original price, dates, `claim_ref`).
    Confirmed(Box<Offer>),
    Rejected(FailureReason),
    AlreadyOwned,
    /// Plain HTTP is not enough (Epic outside its official feed): go through [`Store::inspect`].
    NeedsStorePage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimOutcome {
    /// The final click took place. This is **not** a proof of ownership.
    Clicked,
    /// Stopped before the final click, by decision of the guard.
    Stopped(Refusal),
    AlreadyOwned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    DryRun,
    /// A final click was already recorded for this offer.
    AlreadyClicked,
    NotFree(FailureReason),
    /// Pause or shutdown requested during the attempt.
    Cancelled,
    /// The database cannot be written: without a record, no click.
    NotRecorded,
}

/// Permission for **one** final click. Neither clonable nor copyable: it is consumed.
#[derive(Debug)]
#[must_use]
pub struct FinalClickPermit(());

impl FinalClickPermit {
    /// Reserved for `razzia-core`, after `FreeProof::verify` **and** the write of
    /// `attempt.click_committed_at`. Any other call is a blocking defect in review.
    pub fn after_commit() -> Self {
        Self(())
    }
}

/// Provided by `core` for each attempt. The connector never decides to click by itself.
#[async_trait]
pub trait ClaimGuard: Send + Sync {
    /// To be called just before the final click, with what was just read on the page.
    async fn authorize_final_click(&self, proof: &FreeProof) -> Result<FinalClickPermit, Refusal>;

    /// Data that [`Store::settle`] needs, recorded before the click. Labels and booleans only: no
    /// session data.
    async fn save_recovery(&self, data: &RecoveryData) -> Result<(), Refusal>;
}

/// GOG: state of the marketing subscriptions before the claim.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryData {
    pub toggles: Vec<Toggle>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Toggle {
    pub key: String,
    pub enabled: bool,
}

/// A store. One implementation per module in `razzia-stores`.
///
/// Any webview created by a method is destroyed before it returns, errors included.
#[async_trait]
pub trait Store: Send + Sync {
    fn id(&self) -> StoreId;

    async fn session(&self, account: &AccountId) -> Result<SessionStatus, StoreError>;

    /// Opens the real login page and waits. The user types everything themselves.
    async fn login(&self, account: &AccountId) -> Result<SessionStatus, StoreError>;

    /// Really deletes the profile from the disk.
    async fn logout(&self, account: &AccountId) -> Result<(), StoreError>;

    /// Reads the offer on its product page, inside the session.
    async fn inspect(&self, account: &AccountId, offer: &Offer)
    -> Result<Confirmation, StoreError>;

    /// Ownership read back from the store.
    async fn owns(&self, account: &AccountId, offer: &Offer) -> Result<Ownership, StoreError>;

    /// Goes up to the final button, asks for permission, then clicks at most once.
    ///
    /// Epic then shows the waiver of the right of withdrawal. The author chose to accept it
    /// automatically: this acceptance extends the click already permitted, and is allowed only if
    /// the text is recognized word for word. Otherwise: [`ActionReason::AcceptTerms`].
    async fn claim(
        &self,
        account: &AccountId,
        offer: &Offer,
        guard: &dyn ClaimGuard,
    ) -> Result<ClaimOutcome, StoreError>;

    /// Restores what the claim changed. Idempotent, replayed after a crash.
    async fn settle(&self, _account: &AccountId, _data: &RecoveryData) -> Result<(), StoreError> {
        Ok(())
    }

    /// Opens the relevant page so the user can finish, and returns when it closes.
    async fn open_for_user(
        &self,
        account: &AccountId,
        offer: Option<&Offer>,
        reason: Option<ActionReason>,
    ) -> Result<(), StoreError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFailure {
    pub source: SourceId,
    pub reason: FailureReason,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiscoveryReport {
    /// Deduplicated by [`Offer::id`], current and upcoming. `ends_at` may be missing: the offer is
    /// then over once it is gone from two reports in a row without a failure of its sources.
    pub offers: Vec<Offer>,
    /// A failing source does not prevent the others from succeeding.
    pub failures: Vec<SourceFailure>,
}

/// Implemented by `razzia-discovery`, over HTTP only.
#[async_trait]
pub trait Discovery: Send + Sync {
    /// `stores`: active stores. A store missing from the list is not contacted, and GamerPower is
    /// not queried if the list is empty.
    async fn discover(&self, now: DateTime<Utc>, stores: &[StoreId]) -> DiscoveryReport;

    /// Public details of the game, without an account or a cookie. `language`: wanted BCP 47 tag,
    /// with English as a fallback.
    async fn details(&self, _offer: &Offer, _language: &str) -> Result<GameDetails, StoreError> {
        Err(StoreError::Internal("details not available"))
    }

    /// GamerPower never confirms: only the store's answer counts.
    async fn confirm(&self, offer: &Offer, now: DateTime<Utc>) -> Result<Confirmation, StoreError>;
}

/// Total saved, one line per currency.
pub type Savings = Vec<Money>;
