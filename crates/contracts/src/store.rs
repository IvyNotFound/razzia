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
    #[error("réseau indisponible")]
    Network,
    #[error("action requise : {0:?}")]
    Action(ActionReason),
    /// `what` nomme le repère manquant (« bouton final »), jamais le contenu de la page.
    #[error("page inattendue : {what}")]
    StoreChanged { what: &'static str },
    #[error("fermé par l'utilisateur")]
    ClosedByUser,
    /// Renvoyé par [`Store::login`] : Google refuse parfois les webviews. Ne pas contourner.
    #[error("connexion refusée par le fournisseur d'identité")]
    LoginRefused,
    #[error("erreur interne : {0}")]
    Internal(&'static str),
}

/// Vérification d'une offre auprès de la boutique, avant toute tentative d'ajout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirmation {
    /// Offre complétée (prix d'origine, dates, `claim_ref`).
    Confirmed(Box<Offer>),
    Rejected(FailureReason),
    AlreadyOwned,
    /// HTTP simple insuffisant (Epic hors flux officiel) : passer par [`Store::inspect`].
    NeedsStorePage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimOutcome {
    /// Le clic final a eu lieu. Ce n'est **pas** une preuve de possession.
    Clicked,
    /// Arrêt avant le clic final, sur décision du garde.
    Stopped(Refusal),
    AlreadyOwned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    DryRun,
    /// Un clic final a déjà été enregistré pour cette offre.
    AlreadyClicked,
    NotFree(FailureReason),
    /// Mise en pause ou arrêt demandé pendant la tentative.
    Cancelled,
    /// Écriture en base impossible : sans trace, pas de clic.
    NotRecorded,
}

/// Autorisation d'**un** clic final. Ni clonable ni copiable : elle se consomme.
#[derive(Debug)]
#[must_use]
pub struct FinalClickPermit(());

impl FinalClickPermit {
    /// Réservé à `razzia-core`, après `FreeProof::verify` **et** l'écriture de
    /// `attempt.click_committed_at`. Tout autre appel est un défaut bloquant en relecture.
    pub fn after_commit() -> Self {
        Self(())
    }
}

/// Fourni par `core` à chaque tentative. Le connecteur ne décide jamais lui-même de cliquer.
#[async_trait]
pub trait ClaimGuard: Send + Sync {
    /// À appeler juste avant le clic final, avec ce qui vient d'être lu sur la page.
    async fn authorize_final_click(&self, proof: &FreeProof) -> Result<FinalClickPermit, Refusal>;

    /// Données nécessaires à [`Store::settle`], enregistrées avant le clic.
    /// Libellés et booléens seulement : aucune donnée de session.
    async fn save_recovery(&self, data: &RecoveryData) -> Result<(), Refusal>;
}

/// GOG : état des abonnements marketing avant l'ajout.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryData {
    pub toggles: Vec<Toggle>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Toggle {
    pub key: String,
    pub enabled: bool,
}

/// Une boutique. Une implémentation par module dans `razzia-stores`.
///
/// Toute webview créée par une méthode est détruite avant son retour, erreurs comprises.
#[async_trait]
pub trait Store: Send + Sync {
    fn id(&self) -> StoreId;

    async fn session(&self, account: &AccountId) -> Result<SessionStatus, StoreError>;

    /// Ouvre la vraie page de connexion et attend. L'utilisateur saisit tout lui-même.
    async fn login(&self, account: &AccountId) -> Result<SessionStatus, StoreError>;

    /// Efface réellement le profil sur le disque.
    async fn logout(&self, account: &AccountId) -> Result<(), StoreError>;

    /// Lit l'offre sur sa page produit, dans la session.
    async fn inspect(&self, account: &AccountId, offer: &Offer)
    -> Result<Confirmation, StoreError>;

    /// Possession relue auprès de la boutique.
    async fn owns(&self, account: &AccountId, offer: &Offer) -> Result<Ownership, StoreError>;

    /// Va jusqu'au bouton final, demande l'autorisation, puis clique au plus une fois.
    ///
    /// Epic affiche ensuite la renonciation au droit de rétractation. L'auteur a choisi de
    /// l'accepter automatiquement : cette acceptation prolonge le clic déjà autorisé, et n'est
    /// permise que si le texte est reconnu mot pour mot. Sinon : [`ActionReason::AcceptTerms`].
    async fn claim(
        &self,
        account: &AccountId,
        offer: &Offer,
        guard: &dyn ClaimGuard,
    ) -> Result<ClaimOutcome, StoreError>;

    /// Remet en l'état ce que l'ajout a modifié. Idempotent, rejoué après un crash.
    async fn settle(&self, _account: &AccountId, _data: &RecoveryData) -> Result<(), StoreError> {
        Ok(())
    }

    /// Ouvre la page utile pour que l'utilisateur termine, et rend la main à la fermeture.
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
    /// Dédoublonnées par [`Offer::id`], en cours et à venir. `ends_at` peut manquer : l'offre est
    /// alors finie quand elle disparaît de deux rapports de suite sans panne de ses sources.
    pub offers: Vec<Offer>,
    /// Une source en panne n'empêche pas les autres d'aboutir.
    pub failures: Vec<SourceFailure>,
}

/// Implémenté par `razzia-discovery`, en HTTP seulement.
#[async_trait]
pub trait Discovery: Send + Sync {
    /// `stores` : boutiques actives. Une boutique absente de la liste n'est pas contactée, et
    /// GamerPower n'est pas interrogé si la liste est vide.
    async fn discover(&self, now: DateTime<Utc>, stores: &[StoreId]) -> DiscoveryReport;

    /// Fiche publique du jeu, sans compte ni cookie. `language` : étiquette BCP 47 souhaitée,
    /// l'anglais à défaut.
    async fn details(&self, _offer: &Offer, _language: &str) -> Result<GameDetails, StoreError> {
        Err(StoreError::Internal("fiche non disponible"))
    }

    /// GamerPower ne confirme jamais : seule la réponse de la boutique compte.
    async fn confirm(&self, offer: &Offer, now: DateTime<Utc>) -> Result<Confirmation, StoreError>;
}

/// Total économisé, une ligne par devise.
pub type Savings = Vec<Money>;
